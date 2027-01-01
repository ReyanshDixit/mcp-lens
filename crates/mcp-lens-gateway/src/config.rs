use crate::{Downstream, HttpConfig};
use mcp_lens_core::pricing::PricingModel;
use mcp_lens_storage_sqlite::{ServerConfig, SqliteStore, epoch_millis, redact_server_url};
use serde::Deserialize;
use std::{
    collections::HashSet,
    net::Ipv4Addr,
    path::{Path, PathBuf},
    time::{Duration, SystemTime},
};

type Error = Box<dyn std::error::Error + Send + Sync>;

#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub listener: Listener,
    pub storage: Storage,
    pub observability: Observability,
    pub shutdown: Shutdown,
    pub timeout: Timeout,
    pub limits: Limits,
    pub servers: Vec<Server>,
    pub pricing: Vec<Pricing>,
    #[serde(skip)]
    pub file: Option<PathBuf>,
    #[serde(skip)]
    pub legacy_server: Option<Server>,
}

#[derive(Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Listener {
    pub host: String,
    pub port: u16,
    pub mcp_path: String,
    pub allowed_hosts: Vec<String>,
    pub allowed_origins: Vec<String>,
    pub trusted_ingress_acknowledged: bool,
}
impl Default for Listener {
    fn default() -> Self {
        Self {
            host: "127.0.0.1".into(),
            port: 8080,
            mcp_path: "/mcp".into(),
            allowed_hosts: Vec::new(),
            allowed_origins: Vec::new(),
            trusted_ingress_acknowledged: false,
        }
    }
}
#[derive(Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Storage {
    pub db_path: String,
    pub max_connections: u32,
    pub retention_days: u32,
    pub retention_check_interval_secs: u64,
}
impl Default for Storage {
    fn default() -> Self {
        Self {
            db_path: "./mcp-lens.db".into(),
            max_connections: 8,
            retention_days: 30,
            retention_check_interval_secs: 3600,
        }
    }
}
#[derive(Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Observability {
    pub otlp_endpoint: Option<String>,
    pub service_name: String,
    pub sampling_ratio: f64,
    pub log_format: String,
    pub http_rate_microusd: Option<i64>,
}
impl Default for Observability {
    fn default() -> Self {
        Self {
            otlp_endpoint: None,
            service_name: "mcp-lens".into(),
            sampling_ratio: 1.0,
            log_format: "pretty".into(),
            http_rate_microusd: None,
        }
    }
}
#[derive(Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Shutdown {
    pub grace_ms: u64,
}
impl Default for Shutdown {
    fn default() -> Self {
        Self { grace_ms: 30_000 }
    }
}
#[derive(Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Timeout {
    pub downstream_ms: u64,
    pub http_header_ms: u64,
}
impl Default for Timeout {
    fn default() -> Self {
        Self {
            downstream_ms: 30_000,
            http_header_ms: 30_000,
        }
    }
}
#[derive(Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Limits {
    pub max_inflight: usize,
    pub max_inflight_per_server: usize,
    pub max_payload_bytes: usize,
}
impl Default for Limits {
    fn default() -> Self {
        Self {
            max_inflight: 1024,
            max_inflight_per_server: 256,
            max_payload_bytes: mcp_lens_core::operations::DEFAULT_MAX_PAYLOAD_BYTES,
        }
    }
}
fn enabled() -> bool {
    true
}
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Server {
    pub name: String,
    pub transport: String,
    pub command: Option<String>,
    pub args: Option<Vec<String>>,
    pub url: Option<String>,
    #[serde(default = "enabled")]
    pub enabled: bool,
}
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Pricing {
    pub server: String,
    pub tool: Option<String>,
    pub model: String,
    pub prompt_rate_per_million_micro_cents: Option<i64>,
    pub completion_rate_per_million_micro_cents: Option<i64>,
    pub cost_micro_cents: Option<i64>,
    pub rate_per_second_micro_cents: Option<i64>,
}
fn invalid(key: &str, value: impl std::fmt::Debug, expected: &str) -> Error {
    format!("{key} = {value:?}: expected {expected}").into()
}
fn url_valid(value: &str) -> bool {
    value.split_once("://").is_some_and(|(scheme, _)| {
        scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https")
    }) && !value.chars().any(char::is_whitespace)
        && reqwest::Url::parse(value).is_ok_and(|url| url.host_str().is_some())
}
fn positive_timer(key: &str, value: u64, duration: Duration) -> Result<(), Error> {
    if value == 0 || std::time::Instant::now().checked_add(duration).is_none() {
        return Err(invalid(key, value, "positive duration within timer range"));
    }
    Ok(())
}

impl Server {
    fn validate(&self) -> Result<(), Error> {
        let key = |field: &str| format!("servers[{}].{field}", self.name);
        if !(1..=64).contains(&self.name.len())
            || self.name.starts_with('-')
            || !self
                .name
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
        {
            return Err(invalid(
                "servers.name",
                &self.name,
                "a slug of 1 to 64 ASCII alphanumeric, hyphen or underscore characters, not beginning with a hyphen",
            ));
        }
        match self.transport.as_str() {
            "stdio" => {
                if self.command.as_ref().is_none_or(|v| v.trim().is_empty()) {
                    return Err(invalid(
                        &key("command"),
                        &self.command,
                        "nonempty stdio command",
                    ));
                }
                if self.url.is_some() {
                    return Err(invalid(&key("url"), "present", "absent for stdio"));
                }
            }
            "http" => {
                if self.url.as_ref().is_none_or(|v| !url_valid(v)) {
                    return Err(invalid(
                        &key("url"),
                        self.url.as_deref().map(redact_url),
                        "absolute http or https URL",
                    ));
                }
                if self.command.is_some() || self.args.is_some() {
                    return Err(invalid(&key("command/args"), "present", "absent for http"));
                }
            }
            _ => return Err(invalid(&key("transport"), &self.transport, "stdio or http")),
        }
        Ok(())
    }
    pub fn downstream(&self) -> Result<Downstream, Error> {
        self.validate()?;
        Ok(if self.transport == "stdio" {
            Downstream::Stdio {
                program: self.command.clone().ok_or("missing command")?,
                args: self.args.clone().unwrap_or_default(),
            }
        } else {
            Downstream::Http {
                url: self.url.clone().ok_or("missing URL")?,
            }
        })
    }
    fn record(&self) -> Result<ServerConfig, Error> {
        Ok(ServerConfig {
            name: self.name.clone(),
            transport: self.transport.clone(),
            command: self.command.clone(),
            args_json: if self.transport == "stdio" {
                Some(serde_json::to_string(
                    &self.args.clone().unwrap_or_default(),
                )?)
            } else {
                None
            },
            url: self.url.clone(),
            pricing_model_id: None,
            enabled: self.enabled,
        })
    }
}
impl Pricing {
    pub fn model(&self) -> Result<PricingModel, Error> {
        let rate = |name: &str, v: Option<i64>| {
            v.filter(|v| *v >= 0).ok_or_else(|| {
                invalid(
                    &format!("pricing[{}].{name}", self.server),
                    v,
                    "required nonnegative integer",
                )
            })
        };
        let extra = |v: bool| {
            if v {
                Err(invalid(
                    "pricing fields",
                    &self.model,
                    "only fields belonging to selected model",
                ))
            } else {
                Ok(())
            }
        };
        let tokens = self.prompt_rate_per_million_micro_cents.is_some()
            || self.completion_rate_per_million_micro_cents.is_some();
        match self.model.as_str() {
            "token" => {
                extra(
                    self.cost_micro_cents.is_some() || self.rate_per_second_micro_cents.is_some(),
                )?;
                Ok(PricingModel::Token {
                    prompt_rate_per_million_micro_cents: rate(
                        "prompt_rate_per_million_micro_cents",
                        self.prompt_rate_per_million_micro_cents,
                    )?,
                    completion_rate_per_million_micro_cents: rate(
                        "completion_rate_per_million_micro_cents",
                        self.completion_rate_per_million_micro_cents,
                    )?,
                })
            }
            "fixed" => {
                extra(tokens || self.rate_per_second_micro_cents.is_some())?;
                Ok(PricingModel::Fixed {
                    cost_micro_cents: rate("cost_micro_cents", self.cost_micro_cents)?,
                })
            }
            "duration" => {
                extra(tokens || self.cost_micro_cents.is_some())?;
                Ok(PricingModel::Duration {
                    rate_per_second_micro_cents: rate(
                        "rate_per_second_micro_cents",
                        self.rate_per_second_micro_cents,
                    )?,
                })
            }
            _ => Err(invalid(
                "pricing.model",
                &self.model,
                "token, fixed or duration",
            )),
        }
    }
}

impl Config {
    pub fn load(cli: Option<PathBuf>) -> Result<Self, Error> {
        Self::load_with(cli, Path::new("mcp-lens.toml"), |key| {
            match std::env::var(key) {
                Ok(v) => Ok(Some(v)),
                Err(std::env::VarError::NotPresent) => Ok(None),
                Err(e) => Err(invalid(key, e, "UTF-8 environment value")),
            }
        })
    }
    pub fn load_with(
        cli: Option<PathBuf>,
        default: &Path,
        env: impl Fn(&str) -> Result<Option<String>, Error>,
    ) -> Result<Self, Error> {
        let explicit = match cli {
            Some(path) => Some(path),
            None => env("MCP_LENS_CONFIG")?.map(PathBuf::from),
        };
        let file = match explicit {
            Some(path) => Some(path),
            None if default.try_exists()? => Some(default.to_owned()),
            None => None,
        };
        let mut config: Self = match &file {
            Some(path) => {
                let source = std::fs::read_to_string(path)
                    .map_err(|e| format!("config file {}: {e}", path.display()))?;
                toml::from_str(&source).map_err(|e| {
                    let position = e.span().map_or_else(String::new, |span| {
                        format!(" at byte {}", span.start)
                    });
                    format!("config file {}: invalid TOML or configuration field{position} (input redacted)", path.display())
                })?
            }
            None => Self::default(),
        };
        config.file = file;
        macro_rules! override_value {
            ($field:expr, $key:literal, $expected:literal) => {
                if let Some(value) = env($key)? {
                    $field = value.parse().map_err(|_| invalid($key, value, $expected))?;
                }
            };
        }
        override_value!(
            config.listener.host,
            "MCP_LENS_BIND_ADDR",
            "127.0.0.1 or 0.0.0.0"
        );
        override_value!(
            config.listener.host,
            "MCP_LENS_HOST",
            "127.0.0.1 or 0.0.0.0"
        );
        override_value!(config.listener.port, "MCP_LENS_PORT", "integer 1-65535");
        override_value!(
            config.listener.mcp_path,
            "MCP_LENS_PATH",
            "absolute static route"
        );
        if let Some(value) = env("MCP_LENS_ALLOWED_HOSTS")? {
            config.listener.allowed_hosts = if value.trim().is_empty() {
                Vec::new()
            } else {
                value
                    .split(',')
                    .map(|host| host.trim().to_owned())
                    .collect()
            };
        }
        if let Some(value) = env("MCP_LENS_ALLOWED_ORIGINS")? {
            config.listener.allowed_origins = if value.trim().is_empty() {
                Vec::new()
            } else {
                value
                    .split(',')
                    .map(|origin| origin.trim().to_owned())
                    .collect()
            };
        }
        override_value!(
            config.listener.trusted_ingress_acknowledged,
            "MCP_LENS_TRUSTED_INGRESS_ACKNOWLEDGED",
            "true or false"
        );
        override_value!(config.storage.db_path, "MCP_LENS_DATABASE", "SQLite path");
        override_value!(config.storage.db_path, "MCP_LENS_DB_PATH", "SQLite path");
        override_value!(
            config.storage.max_connections,
            "MCP_LENS_SQLITE_MAX_CONNECTIONS",
            "positive u32 integer"
        );
        override_value!(
            config.storage.retention_days,
            "MCP_LENS_RETENTION_DAYS",
            "u32 integer, 0 disables retention"
        );
        override_value!(
            config.storage.retention_check_interval_secs,
            "MCP_LENS_RETENTION_CHECK_INTERVAL_SECS",
            "positive u64 integer"
        );
        override_value!(
            config.observability.service_name,
            "OTEL_SERVICE_NAME",
            "nonempty name"
        );
        override_value!(
            config.observability.service_name,
            "MCP_LENS_SERVICE_NAME",
            "nonempty name"
        );
        override_value!(
            config.observability.sampling_ratio,
            "MCP_LENS_SAMPLING_RATIO",
            "finite ratio 0.0 to 1.0"
        );
        override_value!(
            config.observability.log_format,
            "MCP_LENS_LOG_FORMAT",
            "json or pretty (text alias)"
        );
        if env("MCP_LENS_LOG_FORMAT")?.as_deref() == Some("text") {
            config.observability.log_format = "pretty".into();
        }
        if let Some(endpoint) = env("OTEL_EXPORTER_OTLP_TRACES_ENDPOINT")? {
            config.observability.otlp_endpoint = Some(endpoint);
        } else if let Some(base) = env("OTEL_EXPORTER_OTLP_ENDPOINT")? {
            if !url_valid(&base) || base.contains(['?', '#']) {
                return Err(invalid(
                    "OTEL_EXPORTER_OTLP_ENDPOINT",
                    redact_url(&base),
                    "absolute HTTP(S) base URL without query or fragment",
                ));
            }
            config.observability.otlp_endpoint = Some(format!(
                "{base}{}v1/traces",
                if base.ends_with('/') { "" } else { "/" }
            ));
        }
        override_value!(
            config.shutdown.grace_ms,
            "MCP_LENS_SHUTDOWN_GRACE_MS",
            "positive u64 integer"
        );
        override_value!(
            config.timeout.downstream_ms,
            "MCP_LENS_TIMEOUT_MS",
            "positive u64 integer"
        );
        override_value!(
            config.timeout.http_header_ms,
            "MCP_LENS_HTTP_HEADER_TIMEOUT_MS",
            "positive u64 integer"
        );
        override_value!(
            config.limits.max_inflight,
            "MCP_LENS_MAX_INFLIGHT",
            "positive integer"
        );
        override_value!(
            config.limits.max_inflight_per_server,
            "MCP_LENS_MAX_INFLIGHT_PER_SERVER",
            "positive integer"
        );
        override_value!(
            config.limits.max_payload_bytes,
            "MCP_LENS_MAX_PAYLOAD_BYTES",
            "positive integer"
        );
        if let Some(value) = env("MCP_LENS_HTTP_RATE_MICROUSD")? {
            config.observability.http_rate_microusd = Some(value.parse().map_err(|_| {
                invalid("MCP_LENS_HTTP_RATE_MICROUSD", value, "nonnegative integer")
            })?);
        }
        let url = env("MCP_LENS_DOWNSTREAM_HTTP")?;
        let command = env("MCP_LENS_DOWNSTREAM_COMMAND")?;
        let args = env("MCP_LENS_DOWNSTREAM_ARGS")?;
        let name = env("MCP_LENS_SERVER_NAME")?;
        if url.is_some() || command.is_some() {
            if config.servers.len() > 1 {
                return Err(invalid(
                    "MCP_LENS_DOWNSTREAM_HTTP/COMMAND",
                    config.servers.len(),
                    "legacy env-var downstream config only supports single-server deployments; multi-server requires TOML",
                ));
            }
            if url.is_some() && command.is_some() {
                return Err(invalid(
                    "MCP_LENS_DOWNSTREAM_HTTP/COMMAND",
                    "both set",
                    "exactly one",
                ));
            }
            let legacy = Server {
                name: name.unwrap_or_else(|| "downstream".into()),
                transport: if url.is_some() { "http" } else { "stdio" }.into(),
                command,
                args: if url.is_none() {
                    Some(
                        serde_json::from_str(args.as_deref().unwrap_or("[]")).map_err(|e| {
                            invalid(
                                "MCP_LENS_DOWNSTREAM_ARGS",
                                format!(
                                    "invalid JSON at line {}, column {} (input redacted)",
                                    e.line(),
                                    e.column()
                                ),
                                "JSON array of strings",
                            )
                        })?,
                    )
                } else {
                    None
                },
                url,
                enabled: true,
            };
            config.legacy_server = Some(legacy);
        } else if let Some(name) = name {
            if name.trim().is_empty() {
                return Err(invalid("MCP_LENS_SERVER_NAME", name, "nonempty name"));
            }
            let mut enabled = config.servers.iter().filter(|s| s.enabled);
            if let Some(server) = enabled.next()
                && enabled.next().is_none()
            {
                let mut override_server = server.clone();
                override_server.name = name;
                config.legacy_server = Some(override_server);
            }
        }
        config.validate()?;
        Ok(config)
    }
    pub fn http(&self) -> Result<HttpConfig, Error> {
        if self.listener.port == 0 {
            return Err(invalid("listener.port", self.listener.port, "1-65535"));
        }
        let mut http = HttpConfig::new(self.listener.mcp_path.clone(), self.listener.port)
            .map_err(|e| invalid("listener.mcp_path", &self.listener.mcp_path, e))?;
        http.bind_ip = match self.listener.host.parse::<Ipv4Addr>() {
            Ok(ip @ (Ipv4Addr::LOCALHOST | Ipv4Addr::UNSPECIFIED)) => ip,
            _ => {
                return Err(invalid(
                    "listener.host",
                    &self.listener.host,
                    "127.0.0.1 or 0.0.0.0",
                ));
            }
        };
        for host in &self.listener.allowed_hosts {
            if !HttpConfig::valid_authority(host) {
                return Err(invalid(
                    "listener.allowed_hosts",
                    host,
                    "hostname or authority without user info or wildcards",
                ));
            }
        }
        http.allowed_hosts.clone_from(&self.listener.allowed_hosts);
        for origin in &self.listener.allowed_origins {
            let origin = HttpConfig::normalized_origin(origin).ok_or_else(|| {
                invalid(
                    "listener.allowed_origins",
                    "invalid origin (input redacted)",
                    "exact HTTP(S) origin without path, query, fragment, credentials or wildcard",
                )
            })?;
            if !http.allowed_origins.contains(&origin) {
                http.allowed_origins.push(origin);
            }
        }
        Ok(http)
    }
    pub fn validate(&self) -> Result<(), Error> {
        self.http()?;
        if self.storage.max_connections == 0 {
            return Err(invalid("storage.max_connections", 0, "positive integer"));
        }
        positive_timer(
            "storage.retention_check_interval_secs",
            self.storage.retention_check_interval_secs,
            Duration::from_secs(self.storage.retention_check_interval_secs),
        )?;
        positive_timer(
            "shutdown.grace_ms",
            self.shutdown.grace_ms,
            Duration::from_millis(self.shutdown.grace_ms),
        )?;
        positive_timer(
            "timeout.downstream_ms",
            self.timeout.downstream_ms,
            Duration::from_millis(self.timeout.downstream_ms),
        )?;
        positive_timer(
            "timeout.http_header_ms",
            self.timeout.http_header_ms,
            Duration::from_millis(self.timeout.http_header_ms),
        )?;
        if self.limits.max_inflight == 0 {
            return Err(invalid("limits.max_inflight", 0, "positive integer"));
        }
        if self.limits.max_inflight_per_server == 0 {
            return Err(invalid(
                "limits.max_inflight_per_server",
                0,
                "positive integer",
            ));
        }
        if self.limits.max_payload_bytes == 0 {
            return Err(invalid("limits.max_payload_bytes", 0, "positive integer"));
        }
        if !(0.0..=1.0).contains(&self.observability.sampling_ratio) {
            return Err(invalid(
                "observability.sampling_ratio",
                self.observability.sampling_ratio,
                "finite ratio 0.0 to 1.0",
            ));
        }
        if !matches!(self.observability.log_format.as_str(), "json" | "pretty") {
            return Err(invalid(
                "observability.log_format",
                &self.observability.log_format,
                "json or pretty",
            ));
        }
        if self.observability.service_name.trim().is_empty() {
            return Err(invalid(
                "observability.service_name",
                &self.observability.service_name,
                "nonempty service name",
            ));
        }
        if self
            .observability
            .otlp_endpoint
            .as_ref()
            .is_some_and(|v| !url_valid(v))
        {
            return Err(invalid(
                "observability.otlp_endpoint",
                self.observability.otlp_endpoint.as_deref().map(redact_url),
                "absolute http or https URL",
            ));
        }
        if self.observability.http_rate_microusd.is_some_and(|v| v < 0) {
            return Err(invalid(
                "observability.http_rate_microusd",
                self.observability.http_rate_microusd,
                "nonnegative integer",
            ));
        }
        let mut names = HashSet::new();
        for server in &self.servers {
            server.validate()?;
            if !names.insert(&server.name) {
                return Err(invalid("servers.name", &server.name, "unique server name"));
            }
        }
        if let Some(server) = &self.legacy_server {
            server.validate()?;
        }
        let mut keys = HashSet::new();
        for pricing in &self.pricing {
            pricing.model()?;
            if pricing.server.trim().is_empty()
                || pricing.tool.as_ref().is_some_and(|t| t.trim().is_empty())
            {
                return Err(invalid(
                    "pricing.server/tool",
                    (&pricing.server, &pricing.tool),
                    "nonempty names",
                ));
            }
            if !keys.insert((&pricing.server, &pricing.tool)) {
                return Err(invalid(
                    "pricing.server/tool",
                    (&pricing.server, &pricing.tool),
                    "unique pricing key",
                ));
            }
        }
        Ok(())
    }
    pub fn validate_storage(&self) -> Result<(), Error> {
        let path = Path::new(&self.storage.db_path);
        if path == Path::new(":memory:") {
            return Ok(());
        }
        if self.storage.db_path.is_empty() {
            return Err(invalid(
                "storage.db_path",
                &self.storage.db_path,
                "nonempty SQLite path",
            ));
        }
        let parent = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        tempfile::NamedTempFile::new_in(parent).map_err(|e| {
            invalid(
                "storage.db_path",
                &self.storage.db_path,
                &format!("writable parent directory ({e})"),
            )
        })?;
        if path.try_exists()? {
            std::fs::OpenOptions::new()
                .read(true)
                .write(true)
                .open(path)
                .map_err(|e| {
                    invalid(
                        "storage.db_path",
                        &self.storage.db_path,
                        &format!("writable database file ({e})"),
                    )
                })?;
        }
        Ok(())
    }
    pub fn validate_new_database_pricing(&self) -> Result<(), Error> {
        if self.storage.db_path == ":memory:" || !Path::new(&self.storage.db_path).try_exists()? {
            self.validate_pricing_servers(std::iter::empty())?;
        }
        Ok(())
    }

    fn validate_pricing_servers<'a>(
        &'a self,
        existing: impl Iterator<Item = &'a str>,
    ) -> Result<(), Error> {
        let names = existing
            .chain(self.servers.iter().map(|s| s.name.as_str()))
            .chain(self.legacy_server.iter().map(|s| s.name.as_str()))
            .collect::<HashSet<_>>();
        for pricing in &self.pricing {
            if !names.contains(pricing.server.as_str()) {
                return Err(invalid(
                    "pricing.server",
                    &pricing.server,
                    "known configured or stored server",
                ));
            }
        }
        Ok(())
    }

    #[cfg(test)]
    pub fn active_server(&self) -> Result<&Server, Error> {
        self.legacy_server
            .as_ref()
            .or_else(|| self.servers.iter().find(|s| s.enabled))
            .ok_or_else(|| {
                invalid(
                    "servers.enabled",
                    "no enabled server",
                    "one enabled TOML server or legacy MCP_LENS_DOWNSTREAM_HTTP/COMMAND",
                )
            })
    }
    fn effective_servers(&self) -> Vec<Server> {
        let mut servers = self.servers.clone();
        if let Some(legacy) = &self.legacy_server {
            servers.retain(|server| server.name != legacy.name);
            for server in &mut servers {
                server.enabled = false;
            }
            servers.push(legacy.clone());
        }
        servers
    }

    pub fn runtime_servers(&self) -> Result<Vec<Server>, Error> {
        let servers = self.effective_servers();
        if !servers.iter().any(|server| server.enabled) {
            return Err(invalid(
                "servers.enabled",
                "no enabled server",
                "at least one enabled TOML server or legacy MCP_LENS_DOWNSTREAM_HTTP/COMMAND",
            ));
        }
        Ok(servers)
    }

    pub async fn apply_registry(&self, store: &SqliteStore, timestamp: i64) -> Result<(), Error> {
        let existing = store.list_servers().await?;
        self.validate_pricing_servers(existing.iter().map(|s| s.name.as_str()))?;
        for server in &self.effective_servers() {
            store.register_server(&server.record()?).await?;
        }
        for pricing in &self.pricing {
            store
                .seed_pricing(
                    &pricing.server,
                    pricing.tool.as_deref(),
                    &pricing.model()?,
                    timestamp,
                )
                .await?;
        }
        Ok(())
    }
    pub fn listener_exposure_warning(&self) -> Option<&'static str> {
        if self.listener.host == "127.0.0.1" {
            return None;
        }
        Some(if self.listener.trusted_ingress_acknowledged {
            "Non-loopback listener: trusted ingress acknowledged but not verified. The gateway has no built-in authentication, authorization or TLS; Host and Origin checks are not authentication. Restrict access to a trusted network, loopback-published container port, or authenticated TLS reverse proxy."
        } else {
            "Non-loopback listener: trusted ingress not acknowledged. The gateway has no built-in authentication, authorization or TLS; Host and Origin checks are not authentication. Never expose directly; restrict access to a trusted network, loopback-published container port, or authenticated TLS reverse proxy before enabling listener.trusted_ingress_acknowledged."
        })
    }

    pub fn log(&self) {
        let effective_servers = self.effective_servers();
        let registry = effective_servers
            .iter()
            .map(|s| {
                (
                    &s.name,
                    &s.transport,
                    s.command.is_some(),
                    s.args.as_ref().map(Vec::len),
                    s.url.as_ref().map(|v| redact_url(v)),
                    s.enabled,
                )
            })
            .collect::<Vec<_>>();
        tracing::info!(
            file = ?self.file,
            enabled_servers = ?effective_servers.iter().filter(|s| s.enabled).map(|s| &s.name).collect::<Vec<_>>(),
            listener = ?self.listener,
            storage = ?self.storage,
            service_name = %self.observability.service_name,
            sampling_ratio = self.observability.sampling_ratio,
            log_format = %self.observability.log_format,
            otlp_endpoint = %redact_url(self.observability.otlp_endpoint.as_deref().unwrap_or("http://127.0.0.1:4318/v1/traces")),
            shutdown = ?self.shutdown,
            timeout = ?self.timeout,
            limits = ?self.limits,
            servers = ?registry,
            pricing = ?self.pricing,
            legacy_http_rate_microusd = ?self.observability.http_rate_microusd,
            "effective gateway configuration (arguments and URL credentials redacted)"
        );
    }
}
fn redact_url(value: &str) -> String {
    redact_server_url(value)
}
pub fn now() -> Result<i64, Error> {
    Ok(epoch_millis(SystemTime::now())?)
}
#[cfg(test)]
mod redaction_tests {
    use super::*;

    #[test]
    fn startup_url_redaction_keeps_only_origin() {
        assert_eq!(
            redact_url("https://user:password@example.test:8443/private-token?q=secret#hidden"),
            "https://example.test:8443"
        );
        assert_eq!(redact_url("invalid-secret-url"), "<invalid URL, redacted>");
        assert_eq!(
            redact_url(r"https://synthetic-token\@example.test/path"),
            "<invalid URL, redacted>"
        );
    }

    #[test]
    fn invalid_toml_diagnostic_does_not_echo_secret_input() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        std::fs::write(
            &path,
            "[observability]\notlp_endpoint = \"https://example.test/credential-probe",
        )
        .unwrap();
        let error = Config::load_with(Some(path), Path::new("unused"), |_| Ok(None))
            .unwrap_err()
            .to_string();
        assert!(error.contains("invalid TOML or configuration field"));
        assert!(error.contains("byte"));
        assert!(!error.contains("credential-probe"));
    }

    #[test]
    fn generic_otlp_endpoint_appends_path_or_rejects_ambiguous_suffix() {
        let load = |base: &str, exact: Option<&str>| {
            Config::load_with(None, Path::new("/nonexistent/mcp-lens-audit.toml"), |key| {
                Ok(match key {
                    "OTEL_EXPORTER_OTLP_ENDPOINT" => Some(base.into()),
                    "OTEL_EXPORTER_OTLP_TRACES_ENDPOINT" => exact.map(str::to_owned),
                    _ => None,
                })
            })
        };
        for base in [
            "https://example.test/prefix",
            "https://example.test/prefix/",
        ] {
            assert_eq!(
                load(base, None)
                    .unwrap()
                    .observability
                    .otlp_endpoint
                    .as_deref(),
                Some("https://example.test/prefix/v1/traces")
            );
        }
        for base in [
            "https://example.test?key=private",
            "https://example.test/#private",
        ] {
            let error = load(base, None).unwrap_err().to_string();
            assert!(error.contains("OTEL_EXPORTER_OTLP_ENDPOINT"));
            assert!(!error.contains("private"));
            assert_eq!(
                load(base, Some("https://example.test/exact"))
                    .unwrap()
                    .observability
                    .otlp_endpoint
                    .as_deref(),
                Some("https://example.test/exact")
            );
        }
    }
}
