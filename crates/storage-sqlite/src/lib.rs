use async_trait::async_trait;
use mcp_lens_core::{RequestSpan, SpanStore, StorageError, Summary};
use sqlx::SqlitePool;
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions};
use std::path::Path;
use std::time::Duration;

pub struct SqliteStore {
    pool: SqlitePool,
}

fn storage_error(error: sqlx::Error) -> StorageError {
    StorageError(Box::new(error))
}

impl SqliteStore {
    pub async fn open(path: impl AsRef<Path>) -> Result<Self, StorageError> {
        let options = SqliteConnectOptions::new()
            .filename(path)
            .create_if_missing(true)
            .journal_mode(SqliteJournalMode::Wal)
            .busy_timeout(Duration::from_secs(5));
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect_with(options)
            .await
            .map_err(storage_error)?;
        sqlx::query(
            "CREATE TABLE IF NOT EXISTS request_spans (
                id INTEGER PRIMARY KEY,
                method TEXT NOT NULL,
                status INTEGER NOT NULL CHECK(status BETWEEN 100 AND 599),
                duration_micros INTEGER NOT NULL CHECK(duration_micros >= 0),
                cost_microusd INTEGER CHECK(cost_microusd >= 0),
                recorded_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
            )",
        )
        .execute(&pool)
        .await
        .map_err(storage_error)?;
        Ok(Self { pool })
    }
}

#[async_trait]
impl SpanStore for SqliteStore {
    async fn record(&self, span: &RequestSpan) -> Result<(), StorageError> {
        sqlx::query(
            "INSERT INTO request_spans (method, status, duration_micros, cost_microusd)
             VALUES (?, ?, ?, ?)",
        )
        .bind(&span.method)
        .bind(i64::from(span.status))
        .bind(span.duration_micros)
        .bind(span.cost_microusd)
        .execute(&self.pool)
        .await
        .map_err(storage_error)?;
        Ok(())
    }

    async fn summary(&self) -> Result<Summary, StorageError> {
        let (requests, http_errors, attributed_requests, cost_microusd) =
            sqlx::query_as::<_, (i64, i64, i64, i64)>(
                "SELECT COUNT(*), COALESCE(SUM(status >= 400), 0),
                        COUNT(cost_microusd), COALESCE(SUM(cost_microusd), 0)
                 FROM request_spans",
            )
            .fetch_one(&self.pool)
            .await
            .map_err(storage_error)?;
        Ok(Summary {
            requests,
            http_errors,
            attributed_requests,
            cost_microusd,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn persists_and_aggregates_requests() {
        let store = SqliteStore::open(":memory:").await.unwrap();
        assert_eq!(store.summary().await.unwrap(), Summary::default());
        for (status, cost) in [(200, Some(125)), (500, None)] {
            let span = RequestSpan::finished("POST", status, Duration::from_millis(1), cost);
            store.record(&span).await.unwrap();
        }
        assert_eq!(
            store.summary().await.unwrap(),
            Summary {
                requests: 2,
                http_errors: 1,
                attributed_requests: 1,
                cost_microusd: 125,
            }
        );
    }
}
