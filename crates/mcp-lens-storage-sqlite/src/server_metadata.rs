use crate::{ServerConfig, SqliteStore, storage_error};
use mcp_lens_core::StorageError;

const HIDDEN: &str = "[redacted]";

pub fn redact_server_url(value: &str) -> String {
    let structurally_valid = value.split_once("://").is_some_and(|(scheme, authority)| {
        (scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https"))
            && !authority.is_empty()
            && !authority.starts_with('/')
    }) && !value.contains('\\')
        && !value
            .chars()
            .any(|character| character.is_whitespace() || character.is_control());
    if !structurally_valid {
        return "<invalid URL, redacted>".into();
    }
    url::Url::parse(value)
        .ok()
        .filter(|url| matches!(url.scheme(), "http" | "https") && url.host_str().is_some())
        .map(|url| url.origin().ascii_serialization())
        .unwrap_or_else(|| "<invalid URL, redacted>".into())
}

impl ServerConfig {
    pub fn redacted_metadata(&self) -> Self {
        Self {
            command: self.command.as_ref().map(|_| HIDDEN.into()),
            args_json: self.args_json.as_ref().and_then(|value| {
                let args = serde_json::from_str::<Vec<String>>(value).ok()?;
                serde_json::to_string(&vec![HIDDEN; args.len()]).ok()
            }),
            url: self.url.as_deref().map(redact_server_url),
            ..self.clone()
        }
    }
}

impl SqliteStore {
    pub(crate) async fn redact_stored_server_metadata(&self) -> Result<(), StorageError> {
        let mut tx = self.pool.begin().await.map_err(storage_error)?;
        let rows = sqlx::query_as!(ServerConfig, "SELECT name, transport, command, args_json, url, pricing_model_id, enabled AS \"enabled!: bool\" FROM server_config ORDER BY name")
            .fetch_all(&mut *tx).await.map_err(storage_error)?;
        for row in rows {
            let redacted = row.redacted_metadata();
            if redacted != row {
                sqlx::query!(
                    "UPDATE server_config SET command = ?, args_json = ?, url = ? WHERE name = ?",
                    redacted.command,
                    redacted.args_json,
                    redacted.url,
                    redacted.name
                )
                .execute(&mut *tx)
                .await
                .map_err(storage_error)?;
            }
        }
        tx.commit().await.map_err(storage_error)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mcp_lens_core::pricing::PricingModel;

    #[test]
    fn metadata_redaction_is_idempotent_and_fail_closed() {
        let original = ServerConfig {
            name: "historical".into(),
            transport: "stdio".into(),
            command: Some("synthetic-command".into()),
            args_json: Some(r#"["synthetic-argument", "synthetic-token"]"#.into()),
            url: Some("https://synthetic-user:synthetic-password@example.test:8443/path?token=synthetic-query#synthetic-fragment".into()),
            pricing_model_id: Some("price".into()),
            enabled: false,
        };
        let redacted = original.redacted_metadata();
        assert_eq!(redacted.command.as_deref(), Some(HIDDEN));
        assert_eq!(
            redacted.args_json.as_deref(),
            Some(r#"["[redacted]","[redacted]"]"#)
        );
        assert_eq!(redacted.url.as_deref(), Some("https://example.test:8443"));
        assert_eq!(redacted.name, original.name);
        assert_eq!(redacted.transport, original.transport);
        assert_eq!(redacted.pricing_model_id, original.pricing_model_id);
        assert!(!redacted.enabled);
        assert_eq!(redacted.redacted_metadata(), redacted);
        let empty = ServerConfig {
            args_json: Some("[]".into()),
            url: None,
            ..original.clone()
        };
        assert_eq!(empty.redacted_metadata().args_json.as_deref(), Some("[]"));
        let invalid = ServerConfig {
            args_json: Some(r#"["synthetic-secret",2]"#.into()),
            url: Some("not-a-url synthetic-secret".into()),
            ..original
        };
        let invalid = invalid.redacted_metadata();
        assert_eq!(invalid.args_json, None);
        assert_eq!(invalid.url.as_deref(), Some("<invalid URL, redacted>"));
        assert_eq!(invalid.redacted_metadata(), invalid);
        for invalid in [
            "https:synthetic-token",
            "https:///synthetic-token",
            "https://\\synthetic-token",
            "https:// synthetic-token",
            r"https://synthetic-token\@example.test/path",
            "https://synthetic-token%5Cexample.test/path",
            "https://synthetic-token%40example.test/path",
        ] {
            assert_eq!(redact_server_url(invalid), "<invalid URL, redacted>");
        }
        assert_eq!(
            redact_server_url("https://synthetic-token%5C@example.test/path%5Cvalue"),
            "https://example.test"
        );
    }

    #[tokio::test]
    async fn register_and_reopen_scrub_current_and_historical_metadata_preserving_pricing() {
        let directory = tempfile::tempdir().unwrap();
        let db = directory.path().join("registry.db");
        let store = SqliteStore::open_with_max(&db, 2).await.unwrap();
        let model = PricingModel::Fixed {
            cost_micro_cents: 4,
        };
        store
            .seed_pricing("historical", None, &model, 1)
            .await
            .unwrap();
        store
            .register_server(&ServerConfig {
                name: "historical".into(),
                transport: "http".into(),
                command: None,
                args_json: None,
                url: Some("https://user:password@example.test/token?synthetic-query".into()),
                pricing_model_id: None,
                enabled: false,
            })
            .await
            .unwrap();
        let before = store.list_servers().await.unwrap();
        let pricing = before[0].pricing_model_id.clone().unwrap();
        let stored_url: Option<String> =
            sqlx::query_scalar("SELECT url FROM server_config WHERE name='historical'")
                .fetch_one(store.pool())
                .await
                .unwrap();
        assert_eq!(stored_url.as_deref(), Some("https://example.test"));
        sqlx::query("UPDATE server_config SET command=?, args_json=?, url=? WHERE name='historical'")
            .bind("synthetic-command")
            .bind(r#"["synthetic-argument"]"#)
            .bind("https://synthetic-user:synthetic-password@example.test/private?secret=synthetic-query#synthetic-fragment")
            .execute(store.pool()).await.unwrap();
        let read = store.list_servers().await.unwrap();
        assert_eq!(read[0].command.as_deref(), Some(HIDDEN));
        assert_eq!(read[0].args_json.as_deref(), Some(r#"["[redacted]"]"#));
        assert_eq!(read[0].url.as_deref(), Some("https://example.test"));
        store.close().await;
        for _ in 0..2 {
            let store = SqliteStore::open_with_max(&db, 2).await.unwrap();
            let row: (String, String, String, String, bool) =
                sqlx::query_as("SELECT command,args_json,url,pricing_model_id,enabled FROM server_config WHERE name='historical'")
                    .fetch_one(store.pool()).await.unwrap();
            assert_eq!(
                row,
                (
                    HIDDEN.into(),
                    r#"["[redacted]"]"#.into(),
                    "https://example.test".into(),
                    pricing.clone(),
                    false
                )
            );
            store.close().await;
        }
    }
}
