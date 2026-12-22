use mcp_lens_core::{cost::CostAttributor, pricing::PricingModel};
use mcp_lens_storage_sqlite::{
    SqliteCostSink, SqlitePricingConfigSource, SqliteStore, epoch_millis,
};
use std::{
    sync::Arc,
    time::{Duration, SystemTime},
};
use tokio::{sync::watch, task::JoinHandle, time::timeout};

type AppError = Box<dyn std::error::Error + Send + Sync>;

pub async fn open_store(config: &crate::config::Storage) -> Result<Arc<SqliteStore>, AppError> {
    match timeout(
        Duration::from_secs(30),
        SqliteStore::open_with_max(&config.db_path, config.max_connections),
    )
    .await
    {
        Ok(Ok(store)) => Ok(Arc::new(store)),
        Ok(Err(error)) => {
            tracing::error!(%error, "SQLite startup or migration failed");
            Err(error.into())
        }
        Err(_) => Err("SQLite startup or migration timed out".into()),
    }
}

pub async fn close_store(store: &SqliteStore) -> Result<(), AppError> {
    timeout(Duration::from_secs(10), store.close())
        .await
        .map_err(|_| "SQLite pool close timed out".into())
}

#[cfg(test)]
pub async fn register_server(
    store: &SqliteStore,
    name: &str,
    downstream: &mcp_lens_core::protocol::Downstream,
) -> Result<(), AppError> {
    use mcp_lens_core::protocol::Downstream;
    let (transport, command, args_json, url) = match downstream {
        Downstream::Stdio { program, args } => (
            "stdio",
            Some(program.clone()),
            Some(serde_json::to_string(args)?),
            None,
        ),
        Downstream::Http { url } => ("http", None, None, Some(url.clone())),
    };
    store
        .register_server(&mcp_lens_storage_sqlite::ServerConfig {
            name: name.to_owned(),
            transport: transport.into(),
            command,
            args_json,
            url,
            pricing_model_id: None,
            enabled: true,
        })
        .await?;
    Ok(())
}

#[cfg(test)]
pub async fn cost_attributor(
    store: &SqliteStore,
    server: String,
) -> Result<CostAttributor, AppError> {
    cost_attributors(store, [server])
        .await?
        .pop()
        .ok_or_else(|| "missing cost attributor".into())
}

pub async fn cost_attributors(
    store: &SqliteStore,
    servers: impl IntoIterator<Item = String>,
) -> Result<Vec<CostAttributor>, AppError> {
    let pricing = Arc::new(SqlitePricingConfigSource::load(store).await?);
    let sink = Arc::new(SqliteCostSink::new(store));
    let mut costs = Vec::new();
    for server in servers {
        if !pricing.has_models(&server).await {
            tracing::warn!(server_name = %server, "no PricingModel configured; unattributed costs will be recorded as zero");
        }
        costs.push(
            CostAttributor::new(server, pricing.clone(), sink.clone())
                .with_sink_deadline(Duration::from_secs(30)),
        );
    }
    Ok(costs)
}

pub async fn seed_pricing(
    config: &crate::config::Storage,
    args: impl IntoIterator<Item = String>,
) -> Result<(), AppError> {
    let mut args = args.into_iter();
    let mut server = None;
    let mut tool = None;
    let mut model = None;
    while let Some(option) = args.next() {
        let value = args.next().ok_or("missing seed-pricing option value")?;
        match option.as_str() {
            "--server" if server.is_none() => server = Some(value),
            "--tool" if tool.is_none() => tool = Some(value),
            "--model" if model.is_none() => model = Some(value),
            _ => return Err(
                "expected seed-pricing --server <name> --tool <tool-or-wildcard> --model '<json>'"
                    .into(),
            ),
        }
    }
    let server = server.ok_or("missing --server")?;
    let tool = tool.ok_or("missing --tool")?;
    let model: PricingModel = serde_json::from_str(&model.ok_or("missing --model")?)?;
    let store = open_store(config).await?;
    let result = timeout(
        Duration::from_secs(30),
        store.seed_pricing(
            &server,
            (tool != "*").then_some(tool.as_str()),
            &model,
            epoch_millis(SystemTime::now())?,
        ),
    )
    .await;
    close_store(&store).await?;
    result.map_err(|_| "SQLite pricing seed timed out")??;
    tracing::info!(%server, %tool, "pricing model seeded");
    Ok(())
}

pub struct RetentionConfig {
    days: u64,
    interval: Duration,
}

impl RetentionConfig {
    pub fn new(config: &crate::config::Storage) -> Self {
        Self {
            days: u64::from(config.retention_days),
            interval: Duration::from_secs(config.retention_check_interval_secs),
        }
    }

    pub fn spawn(self, store: Arc<SqliteStore>) -> Option<(watch::Sender<bool>, JoinHandle<()>)> {
        if self.days == 0 {
            return None;
        }
        let (stop, mut stopped) = watch::channel(false);
        let task = tokio::spawn(async move {
            let mut interval = tokio::time::interval_at(
                tokio::time::Instant::now() + self.interval,
                self.interval,
            );
            interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            loop {
                tokio::select! {
                    biased;
                    _ = stopped.changed() => break,
                    _ = interval.tick() => {
                        let result = tokio::select! {
                            biased;
                            _ = stopped.changed() => break,
                            result = timeout(Duration::from_secs(30), async {
                                let now = epoch_millis(SystemTime::now())?;
                                let cutoff = now.saturating_sub((self.days * 86_400_000) as i64);
                                store.retain_before(cutoff).await
                            }) => result,
                        };
                        match result {
                            Ok(Ok(_)) => {},
                            Ok(Err(error)) => tracing::warn!(%error, "retention failed"),
                            Err(_) => tracing::warn!("retention pass timed out"),
                        }
                    }
                }
            }
        });
        Some((stop, task))
    }
}
