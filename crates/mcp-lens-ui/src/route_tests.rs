use super::*;
use axum::{
    body::{Body, to_bytes},
    http::{Request, StatusCode},
};
use mcp_lens_core::{
    cost::{CallStatus, CallerIdentity, CostEvent, CostSink},
    pricing::{CostSource, PricingModel},
};
use mcp_lens_storage_sqlite::{ServerConfig, SqliteCostSink, SqliteSpanExporter};
use opentelemetry::trace::{
    Span, SpanContext, SpanId, TraceContextExt, TraceFlags, TraceId, TraceState, Tracer,
    TracerProvider,
};
use opentelemetry_sdk::trace::{Sampler, SdkTracerProvider};
use std::time::{Duration, UNIX_EPOCH};
use tower::ServiceExt;

const NOW: i64 = 1_700_000_000_000;
const TRACE: &str = "0af7651916cd43dd8448eb211c80319c";
const EXTERNAL: &str = "00f067aa0ba902b7";

async fn store() -> Arc<SqliteStore> {
    Arc::new(SqliteStore::open(":memory:").await.unwrap())
}

fn event(
    id: &str,
    server: &str,
    tool: &str,
    status: CallStatus,
    offset: i64,
    cost: i64,
) -> CostEvent {
    CostEvent {
        tool_call_id: id.into(),
        trace_id: Some(TRACE.into()),
        span_id: Some("1234567890abcdef".into()),
        server_name: server.into(),
        tool_name: tool.into(),
        caller: CallerIdentity {
            subject: "alice".into(),
            email: Some("alice@example.test".into()),
            role: Some("reader".into()),
        },
        pricing_model: Some(PricingModel::Fixed {
            cost_micro_cents: cost,
        }),
        cost_source: CostSource::PricingModel,
        cost_micro_cents: cost,
        timestamp: NOW + offset,
        latency_ms: 1200,
        status,
        tenant_id: "default".into(),
    }
}

async fn populated() -> (Arc<SqliteStore>, Router) {
    let store = store().await;
    let sink = SqliteCostSink::new(&store);
    for event in [
        event(
            "call-a",
            "alpha & beta",
            "search/one",
            CallStatus::Ok,
            1000,
            1_230_000,
        ),
        event(
            "call-b",
            "alpha & beta",
            "search/one",
            CallStatus::Ok,
            2000,
            2_000_000,
        ),
        event(
            "call-c",
            "alpha & beta",
            "search/one",
            CallStatus::Ok,
            3000,
            3_000_000,
        ),
        event(
            "call-d",
            "alpha & beta",
            "calculate",
            CallStatus::Error,
            4000,
            4_000_000,
        ),
        event(
            "call-e",
            "second",
            "fetch",
            CallStatus::Timeout,
            5000,
            5_000_000,
        ),
    ] {
        sink.record(event).await.unwrap();
    }
    store
        .seed_pricing(
            "alpha & beta",
            None,
            &PricingModel::Fixed {
                cost_micro_cents: 1_230_000,
            },
            NOW,
        )
        .await
        .unwrap();
    for (name, transport, command, args_json, url, enabled) in [
        (
            "alpha & beta",
            "stdio",
            Some("python3".into()),
            Some("[\"server.py\"]".into()),
            None,
            true,
        ),
        (
            "second",
            "http",
            None,
            None,
            Some("https://example.test/mcp".into()),
            false,
        ),
    ] {
        store
            .register_server(&ServerConfig {
                name: name.into(),
                transport: transport.into(),
                command,
                args_json,
                url,
                pricing_model_id: None,
                enabled,
            })
            .await
            .unwrap();
    }
    let app = router(UiState {
        store: store.clone(),
    });
    (store, app)
}

async fn get(app: &Router, path: &str) -> (StatusCode, String) {
    let response = app
        .clone()
        .oneshot(Request::builder().uri(path).body(Body::empty()).unwrap())
        .await
        .unwrap();
    let status = response.status();
    assert_eq!(response.headers().get("cache-control").unwrap(), "no-store");
    let body = String::from_utf8(
        to_bytes(response.into_body(), 2_000_000)
            .await
            .unwrap()
            .to_vec(),
    )
    .unwrap();
    (status, body)
}

fn range(path: &str) -> String {
    format!("{path}?from={NOW}&to={}", NOW + 10_000)
}

#[tokio::test]
async fn all_routes_render_populated_data_and_navigation() {
    let (store, app) = populated().await;
    let (status, summary) = get(&app, &range("/")).await;
    assert_eq!(status, StatusCode::OK);
    for expected in [
        "Total calls",
        "$0.1523",
        "1.20 s",
        "40.00%",
        "search/one",
        "2023-11-14 22:13:20",
        "Top five tools by cost",
        "href=\"/calls\"",
        "href=\"/servers\"",
        "href=\"/cost\"",
    ] {
        assert!(summary.contains(expected), "missing {expected}");
    }
    let (status, calls) = get(&app, "/calls").await;
    assert_eq!(status, StatusCode::OK);
    for expected in [
        "Showing 1-5 of 5 calls",
        "search/one",
        "$0.0123",
        "badge ok",
        "badge error",
        "badge timeout",
        "/calls/call-a",
    ] {
        assert!(calls.contains(expected), "missing {expected}");
    }
    let (status, detail) = get(&app, "/calls/call-a").await;
    assert_eq!(status, StatusCode::OK);
    for expected in [
        "Call detail",
        "alice@example.test",
        "reader",
        "1230000",
        "$0.0123",
        "pricing_model",
        "Fixed",
        "Trace hierarchy",
        "No spans recorded",
    ] {
        assert!(detail.contains(expected), "missing {expected}");
    }
    let (status, servers) = get(&app, "/servers").await;
    assert_eq!(status, StatusCode::OK);
    for expected in [
        "alpha &amp; beta",
        "python3",
        "server.py",
        "https://example.test/mcp",
        "disabled",
        "live connection state is not tracked",
    ] {
        assert!(servers.contains(expected), "missing {expected}");
    }
    let config = store.list_servers().await.unwrap();
    let price_ref = config
        .iter()
        .find(|server| server.name == "alpha & beta")
        .unwrap()
        .pricing_model_id
        .as_deref()
        .unwrap();
    assert!(servers.contains(price_ref));
    let (status, cost) = get(&app, &range("/cost")).await;
    assert_eq!(status, StatusCode::OK);
    for expected in [
        "By server",
        "By tool",
        "By caller",
        "alice",
        "$0.1523",
        "$0.1023",
        "$0.0623",
        "search/one",
        "Total",
    ] {
        assert!(cost.contains(expected), "missing {expected}");
    }
    let (_, selected) = get(
        &app,
        &format!("/cost?from={NOW}&to={}&server=second", NOW + 10_000),
    )
    .await;
    assert!(selected.contains("Tools for server: second"));
    assert!(selected.contains("fetch"));
    assert!(!selected.contains("search/one"));
}

#[tokio::test]
async fn missing_and_empty_states() {
    let app = router(UiState {
        store: store().await,
    });
    for (path, text) in [
        ("/", "No tool calls recorded in this time range"),
        ("/calls", "No tool calls match these filters"),
        ("/servers", "No servers configured"),
        ("/cost", "No costs recorded in this time range"),
    ] {
        let (status, body) = get(&app, path).await;
        assert_eq!(status, StatusCode::OK);
        assert!(body.contains(text));
    }
    let (status, body) = get(&app, "/calls/absent").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert!(body.contains("Call not found"));
    assert!(body.contains("Back to calls"));
    let (_, cost) = get(&app, "/cost").await;
    assert_eq!(
        cost.matches("No costs recorded in this time range").count(),
        3
    );
}

#[tokio::test]
async fn each_filter_narrows_rows_and_invalid_queries_are_rejected() {
    let (_, app) = populated().await;
    let cases = [
        ("/calls?server=second".into(), vec!["call-e"]),
        ("/calls?tool=calculate".into(), vec!["call-d"]),
        ("/calls?status=timeout".into(), vec!["call-e"]),
        (
            format!("/calls?from={}", NOW + 4000),
            vec!["call-d", "call-e"],
        ),
        (
            format!("/calls?to={}", NOW + 2000),
            vec!["call-a", "call-b"],
        ),
        (
            format!(
                "/calls?server=alpha+%26+beta&tool=search%2Fone&status=ok&from={}&to={}",
                NOW + 2000,
                NOW + 3000
            ),
            vec!["call-b", "call-c"],
        ),
        (
            "/calls?from=&to=&server=&tool=&status=".into(),
            vec!["call-a", "call-b", "call-c", "call-d", "call-e"],
        ),
    ];
    for (path, ids) in cases {
        let (status, body) = get(&app, &path).await;
        assert_eq!(status, StatusCode::OK);
        for id in ["call-a", "call-b", "call-c", "call-d", "call-e"] {
            assert_eq!(
                body.contains(&format!("href=\"/calls/{id}\"")),
                ids.contains(&id),
                "{path} {id}"
            );
        }
    }
    for path in [
        "/calls?page=0",
        "/calls?per_page=0",
        "/calls?status=nope",
        "/calls?from=2&to=1",
        "/?from=nope",
        "/cost?from=3&to=1",
    ] {
        assert_eq!(get(&app, path).await.0, StatusCode::BAD_REQUEST, "{path}");
    }
    let (_, body) = get(&app, "/calls?per_page=999").await;
    assert!(body.contains("name=\"per_page\" value=\"200\""));
}

#[tokio::test]
async fn pagination_preserves_percent_encoded_filters_and_order() {
    let (_, app) = populated().await;
    let base = format!(
        "/calls?server=alpha+%26+beta&tool=search%2Fone&status=ok&from={NOW}&to={}&per_page=1",
        NOW + 10_000
    );
    let (_, first) = get(&app, &format!("{base}&page=1")).await;
    let (_, second) = get(&app, &format!("{base}&page=2")).await;
    assert!(first.contains("/calls/call-c"));
    assert!(!first.contains("/calls/call-b"));
    assert!(second.contains("/calls/call-b"));
    assert!(!second.contains("/calls/call-c"));
    assert!(second.contains("Showing 2-2 of 3 calls"));
    for page in [1, 3] {
        assert!(second.contains(&format!("server=alpha+%26+beta&amp;tool=search%2Fone&amp;status=ok&amp;from={NOW}&amp;to={}&amp;page={page}&amp;per_page=1",NOW+10_000)));
    }
    assert!(second.contains("rel=\"prev\""));
    assert!(second.contains("rel=\"next\""));
    assert!(second.contains("value=\"alpha &amp; beta\""));
    assert!(second.contains("value=\"search/one\""));
}

#[tokio::test]
async fn time_range_applies_to_metrics_and_tool_totals() {
    let (_, app) = populated().await;
    let (_, body) = get(&app, &format!("/?from={}&to={}", NOW + 4000, NOW + 4000)).await;
    assert!(body.contains("$0.0400"));
    assert!(body.contains("100.00%"));
    assert!(body.contains("calculate"));
    assert!(!body.contains("search/one"));
    let (_, empty) = get(&app, &format!("/?from={}&to={}", NOW + 6000, NOW + 7000)).await;
    assert!(empty.contains("No tool calls recorded in this time range"));
}

#[tokio::test]
async fn xss_is_escaped_in_calls_summary_and_detail() {
    let store = store().await;
    let mut malicious = event(
        "malicious",
        "<script>alert(1)</script>",
        "<img src=x onerror=alert(2)>",
        CallStatus::Ok,
        0,
        10,
    );
    malicious.caller.subject = "<script>identity</script>".into();
    SqliteCostSink::new(&store).record(malicious).await.unwrap();
    let app = router(UiState { store });
    for path in [
        "/calls".into(),
        "/calls/malicious".into(),
        range("/"),
        range("/cost"),
    ] {
        let (_, body) = get(&app, &path).await;
        assert!(
            body.contains("&lt;script&gt;alert(1)&lt;/script&gt;"),
            "{path}"
        );
        assert!(!body.contains("<script>"));
        assert!(!body.contains("<img src=x"));
    }
}

#[tokio::test]
async fn maud_escapes_html_characters_in_server_configuration() {
    let store = store().await;
    store
        .register_server(&ServerConfig {
            name: "<b>&\"".into(),
            transport: "stdio".into(),
            command: Some("<cmd>".into()),
            args_json: Some("[\"<arg>\"]".into()),
            url: None,
            pricing_model_id: None,
            enabled: true,
        })
        .await
        .unwrap();
    let app = router(UiState { store });
    let (_, body) = get(&app, "/servers").await;
    assert!(body.contains("&lt;b&gt;&amp;&quot;"));
    assert!(body.contains("&lt;cmd&gt;"));
    assert!(body.contains("&lt;arg&gt;"));
    assert!(!body.contains("<cmd>"));
}

#[tokio::test(flavor = "multi_thread")]
async fn trace_detail_renders_external_parent_and_local_child() {
    let store = store().await;
    let provider = SdkTracerProvider::builder()
        .with_sampler(Sampler::AlwaysOn)
        .with_batch_exporter(SqliteSpanExporter::new(&store))
        .build();
    let tracer = provider.tracer("ui-test");
    let parent = SpanContext::new(
        TraceId::from_hex(TRACE).unwrap(),
        SpanId::from_hex(EXTERNAL).unwrap(),
        TraceFlags::SAMPLED,
        true,
        TraceState::default(),
    );
    let context = opentelemetry::Context::new().with_remote_span_context(parent);
    let time = UNIX_EPOCH + Duration::from_millis(NOW as u64);
    let root = tracer
        .span_builder("root tool")
        .with_start_time(time)
        .start_with_context(&tracer, &context);
    let root_id = root.span_context().span_id().to_string();
    let local_context = opentelemetry::Context::current_with_span(root);
    let mut child = tracer
        .span_builder("child span")
        .with_start_time(time + Duration::from_millis(1))
        .start_with_context(&tracer, &local_context);
    child.set_attribute(opentelemetry::KeyValue::new(
        "unsafe",
        "<script>alert(1)</script>",
    ));
    let child_id = child.span_context().span_id().to_string();
    child.end_with_timestamp(time + Duration::from_millis(3));
    local_context
        .span()
        .end_with_timestamp(time + Duration::from_millis(4));
    tokio::task::spawn_blocking(move || provider.shutdown())
        .await
        .unwrap()
        .unwrap();
    let mut event = event("trace-call", "fixture", "root tool", CallStatus::Ok, 4, 10);
    event.span_id = Some(root_id.clone());
    SqliteCostSink::new(&store).record(event).await.unwrap();
    let app = router(UiState { store });
    let (_, body) = get(&app, "/calls/trace-call").await;
    for text in [
        "root tool",
        "child span",
        EXTERNAL,
        "parent span from external system",
        "data-depth=\"0\"",
        "data-depth=\"1\"",
        &root_id,
        &child_id,
        "&lt;script&gt;alert(1)&lt;/script&gt;",
        "Attributes",
    ] {
        assert!(body.contains(text), "missing {text}");
    }
    assert!(!body.contains("<script>"));
}

#[tokio::test]
async fn summary_top_five_is_ranked_across_servers() {
    let store = store().await;
    let sink = SqliteCostSink::new(&store);
    for i in 1..=7 {
        sink.record(event(
            &format!("rank-{i}"),
            if i % 2 == 0 { "even" } else { "odd" },
            &format!("tool-{i}"),
            CallStatus::Ok,
            i,
            i * 100_000,
        ))
        .await
        .unwrap();
    }
    let app = router(UiState { store });
    let (_, body) = get(&app, &range("/")).await;
    let indices = (3..=7)
        .rev()
        .map(|i| body.find(&format!(">tool-{i}<")).unwrap())
        .collect::<Vec<_>>();
    assert!(indices.windows(2).all(|pair| pair[0] < pair[1]));
    assert!(!body.contains(">tool-1<"));
    assert!(!body.contains(">tool-2<"));
}

#[tokio::test]
async fn trace_filter_pagination_and_links_use_cost_event_rows() {
    let store = store().await;
    let sink = SqliteCostSink::new(&store);
    sink.record(event("trace-a", "first", "tool", CallStatus::Ok, 1, 10))
        .await
        .unwrap();
    sink.record(event("trace-b", "first", "tool", CallStatus::Error, 2, 20))
        .await
        .unwrap();
    let mut other = event("other-trace", "first", "other", CallStatus::Ok, 3, 30);
    other.trace_id = Some("11111111111111111111111111111111".into());
    sink.record(other).await.unwrap();
    let app = router(UiState { store });
    let (_, first) = get(&app, &format!("/calls?trace={TRACE}&per_page=1&page=1")).await;
    assert!(first.contains("Showing 1-1 of 2 calls"));
    assert!(first.contains(r#"href="/calls/trace-b""#));
    assert!(!first.contains(r#"href="/calls/other-trace""#));
    assert!(first.contains(&format!("trace={TRACE}&amp;page=2&amp;per_page=1")));
    let (_, second) = get(&app, &format!("/calls?trace={TRACE}&per_page=1&page=2")).await;
    assert!(second.contains(r#"href="/calls/trace-a""#));
    let (_, filtered) = get(&app, &format!("/calls?trace={TRACE}&status=error")).await;
    assert!(filtered.contains("Showing 1-1 of 1 calls"));
    assert!(filtered.contains(r#"href="/calls/trace-b""#));
    let (_, detail) = get(&app, "/calls/trace-a").await;
    assert!(detail.contains(&format!(r#"href="/calls?trace={TRACE}""#)));
    assert!(detail.contains("View all calls in this trace"));
    let (_, single) = get(&app, "/calls/other-trace").await;
    assert!(!single.contains("View all calls in this trace"));
    let (_, missing) = get(&app, "/calls?trace=missing").await;
    assert!(missing.contains("No tool calls match these filters"));
}

#[tokio::test]
async fn summary_range_indicator_tracks_default_and_explicit_queries() {
    let app = router(UiState {
        store: store().await,
    });
    let (status, default) = get(&app, "/").await;
    assert_eq!(status, StatusCode::OK);
    let field = |name: &str| -> i64 {
        let marker = format!("name=\"{name}\" value=\"");
        default
            .split_once(&marker)
            .unwrap()
            .1
            .split_once('"')
            .unwrap()
            .0
            .parse()
            .unwrap()
    };
    let (from, to) = (field("from"), field("to"));
    assert_eq!(to - from, 86_400_000);
    assert!(default.contains(&format!(
        "<p class=\"muted\">Last 24 hours: {} to {} UTC</p>",
        crate::format::format_timestamp_ms(from),
        crate::format::format_timestamp_ms(to)
    )));
    let (status, explicit) = get(&app, &range("/")).await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        explicit.contains("<p class=\"muted\">2023-11-14 22:13:20 to 2023-11-14 22:13:30 UTC</p>")
    );
    assert!(!explicit.contains("<p class=\"muted\">Last 24 hours: "));
    let (status, changed) = get(&app, &format!("/?from={}&to={}", NOW + 4000, NOW + 5000)).await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        changed.contains("<p class=\"muted\">2023-11-14 22:13:24 to 2023-11-14 22:13:25 UTC</p>")
    );
    assert!(
        !changed.contains("<p class=\"muted\">2023-11-14 22:13:20 to 2023-11-14 22:13:30 UTC</p>")
    );
}

#[tokio::test]
async fn overflow_inducing_costs_render_all_aggregate_sections_without_500() {
    use mcp_lens_core::{RequestSpan, SpanStore};

    let store = store().await;
    let sink = SqliteCostSink::new(&store);
    for (id, amount) in [
        ("max-1", i64::MAX),
        ("max-2", i64::MAX),
        ("normal", 123_456_789),
    ] {
        sink.record(event(id, "fs", "read", CallStatus::Ok, 0, amount))
            .await
            .unwrap();
        store
            .record(&RequestSpan::finished(
                "POST",
                200,
                Duration::from_millis(1),
                Some(amount),
            ))
            .await
            .unwrap();
    }
    let app = router(UiState { store });
    let (status, summary) = get(&app, &range("/")).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(summary.matches("$184,467,440,738.33").count(), 2);
    assert!(summary.contains("<dd>18446744073833008403</dd>"));
    let (status, breakdown) = get(&app, &range("/cost")).await;
    assert_eq!(status, StatusCode::OK);
    for section in ["By server", "By tool", "By caller"] {
        assert!(breakdown.contains(section));
    }
    assert_eq!(breakdown.matches("$184,467,440,738.33").count(), 6);
}

#[tokio::test]
async fn summary_contains_two_accessible_inline_svg_charts_and_unchanged_csp() {
    let (_, app) = populated().await;
    let response = app
        .oneshot(
            Request::builder()
                .uri(range("/"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response.headers().get("content-security-policy").unwrap(),
        "default-src 'none'; style-src 'unsafe-inline'; font-src data:; form-action 'self'; base-uri 'none'; frame-ancestors 'none'"
    );
    let body = String::from_utf8(
        to_bytes(response.into_body(), 2_000_000)
            .await
            .unwrap()
            .to_vec(),
    )
    .unwrap();
    assert_eq!(body.matches("<svg").count(), 2);
    for chart in body.split("<svg").skip(1) {
        let chart = chart.split_once("</svg>").unwrap().0;
        assert!(chart.contains("role=\"img\""));
        assert!(chart.contains("aria-label="));
        assert!(chart.contains("<title>"));
        assert!(chart.contains("<desc>"));
        assert!(chart.contains("<rect"));
    }
    assert!(body.contains("1-minute buckets"));
    assert!(body.contains("<caption>Tools ranked by total cost in the selected range</caption>"));
    assert!(!body.contains("<script"));
    assert!(!body.contains("@import"));
    assert_eq!(body.matches("data:font/woff2;base64,").count(), 2);
    assert!(body.contains(
        "@font-face { font-family: \"Inter\"; font-style: normal; font-weight: 100 900;"
    ));
    assert!(!body.contains("fonts.gstatic.com"));
    assert!(body.contains("href=\"#content\""));
    assert!(body.contains("id=\"content\""));
}

#[tokio::test]
async fn summary_empty_range_renders_no_data_chart_messages() {
    let app = router(UiState {
        store: store().await,
    });
    let (status, body) = get(&app, &range("/")).await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("No tool calls recorded in this time range"));
    assert!(body.matches("No data in this range").count() >= 2);
}

#[test]
fn chart_bucket_size_changes_only_at_range_boundaries() {
    use crate::routes::{TimeRange, chart_bucket_ms};
    for (span, expected) in [
        (0, 60_000),
        (3_600_000, 60_000),
        (3_600_001, 300_000),
        (86_400_000, 300_000),
        (86_400_001, 3_600_000),
        (604_800_000, 3_600_000),
        (604_800_001, 86_400_000),
    ] {
        assert_eq!(
            chart_bucket_ms(TimeRange {
                from: 0,
                to: span,
                default: false
            }),
            expected
        );
    }
    assert_eq!(
        chart_bucket_ms(TimeRange {
            from: i64::MIN,
            to: i64::MAX,
            default: false
        }),
        86_400_000
    );
}

#[tokio::test]
async fn malformed_dashboard_queries_use_themed_error_response() {
    let (_, app) = populated().await;
    for path in [
        "/?from=1&from=2",
        "/calls?server=alpha&server=beta",
        "/cost?server=alpha&server=beta",
    ] {
        let response = app
            .clone()
            .oneshot(Request::builder().uri(path).body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{path}");
        assert_eq!(
            response
                .headers()
                .get("cache-control")
                .and_then(|v| v.to_str().ok()),
            Some("no-store"),
            "{path}"
        );
        assert_eq!(
            response
                .headers()
                .get("content-security-policy")
                .and_then(|v| v.to_str().ok()),
            Some(
                "default-src 'none'; style-src 'unsafe-inline'; font-src data:; form-action 'self'; base-uri 'none'; frame-ancestors 'none'"
            ),
            "{path}"
        );
        assert_eq!(
            response
                .headers()
                .get("content-type")
                .and_then(|v| v.to_str().ok()),
            Some("text/html; charset=utf-8"),
            "{path}"
        );
        let body = String::from_utf8(
            to_bytes(response.into_body(), 2_000_000)
                .await
                .unwrap()
                .to_vec(),
        )
        .unwrap();
        assert!(body.contains("<h1>Invalid dashboard query</h1>"), "{path}");
        assert!(body.contains("Back to summary"), "{path}");
        assert!(
            !body.contains("Failed to deserialize query string"),
            "{path}"
        );
        assert!(!body.contains("duplicate field"), "{path}");
    }
}
