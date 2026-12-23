use mcp_lens_core::operations::Operations;
use opentelemetry_sdk::{
    Resource,
    error::OTelSdkResult,
    trace::{SpanData, SpanExporter},
};
use std::{fmt, time::Duration};

pub struct CountingExporter<E> {
    inner: E,
    operations: Operations,
}

impl<E> CountingExporter<E> {
    pub fn new(inner: E, operations: Operations) -> Self {
        Self { inner, operations }
    }
}

impl<E: fmt::Debug> fmt::Debug for CountingExporter<E> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("CountingExporter")
            .field("inner", &self.inner)
            .finish_non_exhaustive()
    }
}

impl<E: SpanExporter> SpanExporter for CountingExporter<E> {
    async fn export(&self, batch: Vec<SpanData>) -> OTelSdkResult {
        let result = self.inner.export(batch).await;
        if result.is_err() {
            self.operations.record_otlp_export_failure();
        }
        result
    }

    fn shutdown_with_timeout(&self, timeout: Duration) -> OTelSdkResult {
        self.inner.shutdown_with_timeout(timeout)
    }

    fn shutdown(&self) -> OTelSdkResult {
        self.inner.shutdown()
    }

    fn force_flush(&self) -> OTelSdkResult {
        self.inner.force_flush()
    }

    fn set_resource(&mut self, resource: &Resource) {
        self.inner.set_resource(resource);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{Router, body::Bytes, extract::State, http::StatusCode, routing::post};
    use opentelemetry::trace::{Span, Tracer, TracerProvider};
    use opentelemetry_otlp::{Protocol, WithExportConfig, WithHttpConfig};
    use opentelemetry_sdk::trace::{BatchConfigBuilder, BatchSpanProcessor, SdkTracerProvider};
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };

    #[tokio::test]
    async fn terminal_http_export_failure_increments_counter_once() {
        let attempts = Arc::new(AtomicUsize::new(0));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let endpoint = format!("http://{}/v1/traces", listener.local_addr().unwrap());
        let collector_attempts = attempts.clone();
        let server = tokio::spawn(async move {
            let app = Router::new()
                .route(
                    "/v1/traces",
                    post(
                        |State(attempts): State<Arc<AtomicUsize>>, body: Bytes| async move {
                            assert!(!body.is_empty());
                            if attempts.fetch_add(1, Ordering::Relaxed) == 0 {
                                StatusCode::BAD_REQUEST
                            } else {
                                StatusCode::OK
                            }
                        },
                    ),
                )
                .with_state(collector_attempts);
            axum::serve(listener, app).await.unwrap();
        });

        let operations = Operations::default();
        let observed = operations.clone();
        tokio::task::spawn_blocking(move || {
            let client = reqwest::blocking::Client::builder()
                .no_proxy()
                .timeout(Duration::from_secs(2))
                .build()
                .unwrap();
            let exporter = opentelemetry_otlp::SpanExporter::builder()
                .with_http()
                .with_protocol(Protocol::HttpBinary)
                .with_http_client(client)
                .with_endpoint(endpoint)
                .with_timeout(Duration::from_secs(2))
                .build()
                .unwrap();
            let processor =
                BatchSpanProcessor::builder(CountingExporter::new(exporter, observed.clone()))
                    .with_batch_config(
                        BatchConfigBuilder::default()
                            .with_scheduled_delay(Duration::from_secs(3600))
                            .with_max_queue_size(512)
                            .with_max_export_batch_size(512)
                            .build(),
                    )
                    .build();
            let provider = SdkTracerProvider::builder()
                .with_sampler(opentelemetry_sdk::trace::Sampler::AlwaysOn)
                .with_span_processor(processor)
                .build();
            let tracer = provider.tracer("otlp-counter-test");
            assert_eq!(observed.otlp_export_failures(), 0);
            tracer.start("failed-export-one").end();
            tracer.start("failed-export-two").end();
            assert!(provider.force_flush().is_err());
            assert_eq!(observed.otlp_export_failures(), 1);
            tracer.start("successful-export").end();
            provider.force_flush().unwrap();
            assert_eq!(observed.otlp_export_failures(), 1);
            provider.shutdown().unwrap();
        })
        .await
        .unwrap();
        assert_eq!(attempts.load(Ordering::Relaxed), 2);
        assert_eq!(operations.otlp_export_failures(), 1);
        assert!(operations.prometheus().contains(
            "# TYPE mcp_lens_otlp_export_failures_total counter\nmcp_lens_otlp_export_failures_total 1\n"
        ));
        server.abort();
    }
}
