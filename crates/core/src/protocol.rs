use rmcp::{
    ServerHandler,
    model::{Implementation, ServerCapabilities, ServerConfig},
    transport::streamable_http_server::{
        StreamableHttpServerConfig, StreamableHttpService, session::local::LocalSessionManager,
    },
};
use std::sync::Arc;

#[derive(Clone)]
pub struct LensServer;

impl ServerHandler for LensServer {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::default())
            .with_server_info(Implementation::new("mcp-lens", env!("CARGO_PKG_VERSION")))
    }
}

pub fn streamable_http() -> StreamableHttpService<LensServer, LocalSessionManager> {
    StreamableHttpService::new(
        || Ok(LensServer),
        Arc::new(LocalSessionManager::default()),
        StreamableHttpServerConfig::default(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identifies_server_without_advertising_unsupported_tools() {
        let config = LensServer.get_info();
        assert_eq!(config.server_info.name, "mcp-lens");
        assert!(config.capabilities.tools.is_none());
    }
}
