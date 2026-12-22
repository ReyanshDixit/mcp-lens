use mcp_lens_core::{cost::CostAttributor, pricing::PricingModel};
use mcp_lens_storage_sqlite::{
    SqliteCostSink, SqlitePricingConfigSource, SqliteStore, epoch_millis,
};
use std::{
    path::PathBuf,
    sync::Arc,
    time::{Duration, SystemTime},
};
use tokio::{sync::watch, task::JoinHandle};

type AppError = Box<dyn std::error::Error + Send + Sync>;

pub async fn open_store() -> Result<Arc<SqliteStore>, AppError> {
    let path = std::env::var_os("MCP_LENS_DB_PATH")
        .or_else(|| std::env::var_os("MCP_LENS_DATABASE"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("./mcp-lens.db"));
    match SqliteStore::open(path).await {
        Ok(store) => Ok(Arc::new(store)),
        Err(error) => {
            tracing::error!(%error, "SQLite startup or migration failed");
            Err(error.into())
        }
    }
}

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

pub async fn cost_attributor(
    store: &SqliteStore,
    server: String,
) -> Result<CostAttributor, AppError> {
    let pricing = Arc::new(SqlitePricingConfigSource::load(store).await?);
    if !pricing.has_models(&server).await {
        tracing::warn!(server_name = %server, "no PricingModel configured; unattributed costs will be recorded as zero");
    }
    Ok(
        CostAttributor::new(server, pricing, Arc::new(SqliteCostSink::new(store)))
            .with_sink_deadline(Duration::from_secs(30)),
    )
}

pub async fn seed_pricing(args: impl IntoIterator<Item = String>) -> Result<(), AppError> {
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
    let store = open_store().await?;
    let result = store
        .seed_pricing(
            &server,
            (tool != "*").then_some(tool.as_str()),
            &model,
            epoch_millis(SystemTime::now())?,
        )
        .await;
    store.close().await;
    result?;
    tracing::info!(%server, %tool, "pricing model seeded");
    Ok(())
}

pub struct RetentionConfig {
    days: u64,
    interval: Duration,
}

impl RetentionConfig {
    pub fn from_env() -> Result<Self, AppError> {
        fn value(name: &str, default: u64) -> Result<u64, AppError> {
            match std::env::var(name) {
                Ok(value) => Ok(value.parse()?),
                Err(std::env::VarError::NotPresent) => Ok(default),
                Err(error) => Err(error.into()),
            }
        }
        let days = value("MCP_LENS_RETENTION_DAYS", 30)?;
        let interval = value("MCP_LENS_RETENTION_CHECK_INTERVAL_SECS", 3600)?;
        if interval == 0
            || i64::try_from(days)
                .ok()
                .and_then(|days| days.checked_mul(86_400_000))
                .is_none()
        {
            return Err("invalid retention configuration".into());
        }
        let interval = Duration::from_secs(interval);
        tokio::time::Instant::now()
            .checked_add(interval)
            .ok_or("retention interval exceeds timer range")?;
        Ok(Self { days, interval })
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
                            result = async {
                                let now = epoch_millis(SystemTime::now())?;
                                let cutoff = now.saturating_sub((self.days * 86_400_000) as i64);
                                store.retain_before(cutoff).await
                            } => result,
                        };
                        if let Err(error) = result { tracing::warn!(%error, "retention failed"); }
                    }
                }
            }
        });
        Some((stop, task))
    }
}
