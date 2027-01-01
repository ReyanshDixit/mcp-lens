#![cfg(unix)]

mod recovery_support;

use recovery_support::{Fixture, Gateway, connect_read_only};
use sqlx::{Connection, SqliteConnection, migrate::Migrator, sqlite::SqliteConnectOptions};
use std::path::Path;

const MIGRATIONS: [(&str, &[u8]); 3] = [
    (
        "0001_request_spans.sql",
        include_bytes!("../../mcp-lens-storage-sqlite/migrations/0001_request_spans.sql"),
    ),
    (
        "0002_tenants_cost_events.sql",
        include_bytes!("../../mcp-lens-storage-sqlite/migrations/0002_tenants_cost_events.sql"),
    ),
    (
        "0003_pricing_servers.sql",
        include_bytes!("../../mcp-lens-storage-sqlite/migrations/0003_pricing_servers.sql"),
    ),
];
const LEGACY_SERVER: &str = "alpha & beta";
const LEGACY_MODEL: &str = r#"{"Fixed":{"cost_micro_cents":1230000}}"#;
const LEGACY_TIMESTAMP: i64 = 1_700_000_000_000;

async fn historical_schema(db: &Path, migrations: usize) -> SqliteConnection {
    let directory = tempfile::tempdir().unwrap();
    for (name, bytes) in MIGRATIONS.iter().take(migrations) {
        std::fs::write(directory.path().join(name), bytes).unwrap();
    }
    let migrator = Migrator::new(directory.path()).await.unwrap();
    let mut conn = SqliteConnection::connect_with(
        &SqliteConnectOptions::new()
            .filename(db)
            .create_if_missing(true)
            .foreign_keys(true),
    )
    .await
    .unwrap();
    migrator.run(&mut conn).await.unwrap();
    conn
}

async fn migration_history(conn: &mut SqliteConnection) -> Vec<(i64, Vec<u8>)> {
    sqlx::query_as(
        "SELECT version, checksum FROM _sqlx_migrations WHERE success=1 ORDER BY version",
    )
    .fetch_all(conn)
    .await
    .unwrap()
}

async fn seed_old_cost(conn: &mut SqliteConnection) {
    sqlx::query(
        "INSERT INTO request_spans (method,status,duration_micros,cost_microusd) VALUES ('POST',200,1000,5)",
    )
    .execute(&mut *conn)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO cost_events (id,tenant_id,tool_call_id,trace_id,span_id,server_name,tool_name,caller_subject,pricing_model_json,cost_source,cost_micro_cents,latency_ms,status,timestamp) VALUES ('historical-row','default','historical-call','00000000000000000000000000000001','0000000000000001',?,'search','historical-caller',?,'pricing_model',1230000,70,'ok',?)",
    )
    .bind(LEGACY_SERVER)
    .bind(LEGACY_MODEL)
    .bind(LEGACY_TIMESTAMP)
    .execute(&mut *conn)
    .await
    .unwrap();
}

async fn assert_old_cost(db: &Path) {
    let mut conn = connect_read_only(db).await;
    let legacy: (String, String, String, i64, i64) = sqlx::query_as(
        "SELECT tool_call_id,server_name,pricing_model_json,cost_micro_cents,timestamp FROM cost_events",
    )
    .fetch_one(&mut conn)
    .await
    .unwrap();
    assert_eq!(
        legacy,
        (
            "historical-call".to_owned(),
            LEGACY_SERVER.to_owned(),
            LEGACY_MODEL.to_owned(),
            1230000,
            LEGACY_TIMESTAMP
        )
    );
    let legacy_http: (String, i64, i64, i64) =
        sqlx::query_as("SELECT method,status,duration_micros,cost_microusd FROM request_spans")
            .fetch_one(&mut conn)
            .await
            .unwrap();
    assert_eq!(legacy_http, ("POST".to_owned(), 200, 1000, 5));
    let integrity: String = sqlx::query_scalar("PRAGMA integrity_check")
        .fetch_one(&mut conn)
        .await
        .unwrap();
    assert_eq!(integrity, "ok");
    conn.close().await.unwrap();
}

#[tokio::test]
async fn current_gateway_applies_missing_registry_migration_without_losing_costs() {
    let directory = tempfile::tempdir().unwrap();
    let db = directory.path().join("prefix.db");
    let mut old = historical_schema(&db, 2).await;
    seed_old_cost(&mut old).await;
    let history = migration_history(&mut old).await;
    assert_eq!(
        history.iter().map(|entry| entry.0).collect::<Vec<_>>(),
        vec![1, 2]
    );
    let missing: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name IN ('server_config','pricing_models')",
    )
    .fetch_one(&mut old)
    .await
    .unwrap();
    assert_eq!(missing, 0);
    old.close().await.unwrap();

    let fixture = Fixture::start().await;
    let mut gateway = Gateway::start(directory.path(), &db, &fixture).await;
    assert_old_cost(&db).await;
    let mut conn = connect_read_only(&db).await;
    let migrated = migration_history(&mut conn).await;
    assert_eq!(migrated.len(), 4);
    assert_eq!(migrated[3].0, 4);
    assert_eq!(&migrated[..2], &history);
    assert_eq!(migrated[2].0, 3);
    assert!(!migrated[2].1.is_empty());
    let tables: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name IN ('server_config','pricing_models')",
    )
    .fetch_one(&mut conn)
    .await
    .unwrap();
    assert_eq!(tables, 2);
    conn.close().await.unwrap();
    let calls = gateway
        .client
        .get(format!("{}/calls?server=alpha%20%26%20beta", gateway.base))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .text()
        .await
        .unwrap();
    assert!(calls.contains("historical-call"));
    assert!(calls.contains("alpha &amp; beta"));
    assert!(fixture.state.completed.lock().unwrap().is_empty());
    assert!(fixture.state.held.lock().unwrap().is_empty());
    gateway.terminate().await;
    println!(
        "upgrade prefix: versions 1 and 2 unchanged, migration 3 applied, historical cost and legacy request span preserved"
    );
}

#[tokio::test]
async fn historical_non_slug_registry_pricing_and_cost_survive_current_startup() {
    let directory = tempfile::tempdir().unwrap();
    let db = directory.path().join("legacy.db");
    let mut old = historical_schema(&db, 3).await;
    seed_old_cost(&mut old).await;
    sqlx::query(
        "INSERT INTO pricing_models (id,server_name,tool_name,model_json,created_at,updated_at) VALUES ('legacy-price',?,NULL,?,?,?)",
    )
    .bind(LEGACY_SERVER)
    .bind(LEGACY_MODEL)
    .bind(LEGACY_TIMESTAMP)
    .bind(LEGACY_TIMESTAMP)
    .execute(&mut old)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO server_config (name,transport,url,pricing_model_id,enabled) VALUES (?,'http','https://example.test/mcp?x=1&y=2','legacy-price',0)",
    )
    .bind(LEGACY_SERVER)
    .execute(&mut old)
    .await
    .unwrap();
    let history = migration_history(&mut old).await;
    assert_eq!(history.len(), 3);
    old.close().await.unwrap();

    let fixture = Fixture::start().await;
    let mut gateway = Gateway::start(directory.path(), &db, &fixture).await;
    assert_old_cost(&db).await;
    let mut conn = connect_read_only(&db).await;
    let migrated = migration_history(&mut conn).await;
    assert_eq!(migrated.len(), 4);
    assert_eq!(&migrated[..3], &history);
    assert_eq!(migrated[3].0, 4);
    let task_id: Option<String> = sqlx::query_scalar(
        "SELECT task_id FROM cost_events WHERE tool_call_id = 'historical-call'",
    )
    .fetch_one(&mut conn)
    .await
    .unwrap();
    assert_eq!(task_id, None);
    let registry: (String, String, String, i64) =
        sqlx::query_as("SELECT name,url,pricing_model_id,enabled FROM server_config WHERE name=?")
            .bind(LEGACY_SERVER)
            .fetch_one(&mut conn)
            .await
            .unwrap();
    assert_eq!(
        registry,
        (
            LEGACY_SERVER.to_owned(),
            "https://example.test".to_owned(),
            "legacy-price".to_owned(),
            0
        )
    );
    let pricing: (String, String, String) = sqlx::query_as(
        "SELECT id,server_name,model_json FROM pricing_models WHERE id='legacy-price'",
    )
    .fetch_one(&mut conn)
    .await
    .unwrap();
    assert_eq!(
        pricing,
        (
            "legacy-price".to_owned(),
            LEGACY_SERVER.to_owned(),
            LEGACY_MODEL.to_owned()
        )
    );
    conn.close().await.unwrap();
    let servers = gateway
        .client
        .get(format!("{}/servers", gateway.base))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .text()
        .await
        .unwrap();
    assert!(servers.contains("alpha &amp; beta"));
    assert!(servers.contains("https://example.test"));
    assert!(!servers.contains("https://example.test/mcp"));
    assert!(!servers.contains("x=1&amp;y=2"));
    assert!(servers.contains("legacy-price"));
    assert!(!servers.contains("alpha & beta"));
    let detail = gateway
        .client
        .get(format!("{}/calls/historical-call", gateway.base))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .text()
        .await
        .unwrap();
    assert!(detail.contains("alpha &amp; beta"));
    assert!(detail.contains("historical-call"));
    assert!(fixture.state.completed.lock().unwrap().is_empty());
    assert!(fixture.state.held.lock().unwrap().is_empty());
    gateway.terminate().await;
    println!(
        "upgrade legacy: migration checksums unchanged, non-slug registry escaped, pricing and cost preserved, integrity_check=ok"
    );
}
