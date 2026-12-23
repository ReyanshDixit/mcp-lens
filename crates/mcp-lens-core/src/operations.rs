use crate::cost::{CallStatus, CostEvent};
use std::{
    collections::BTreeMap,
    fmt::Write,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, AtomicUsize, Ordering},
    },
};
use tokio::sync::watch;

const BUCKETS_MS: [u64; 12] = [5, 10, 25, 50, 100, 250, 500, 1000, 2500, 5000, 10000, 30000];
const SERIES_LIMIT: usize = 1024;
pub const DEFAULT_MAX_PAYLOAD_BYTES: usize = 10 * 1024 * 1024;

struct Admission {
    accepting: bool,
    active: usize,
    per_server: BTreeMap<Arc<str>, usize>,
    rejected: BTreeMap<(Arc<str>, AdmissionRejection), u128>,
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum AdmissionRejection {
    GlobalLimit,
    PerServerLimit,
    ShuttingDown,
}

impl AdmissionRejection {
    pub fn reason(self) -> &'static str {
        match self {
            Self::GlobalLimit => "global_limit",
            Self::PerServerLimit => "per_server_limit",
            Self::ShuttingDown => "shutting_down",
        }
    }
}

#[derive(Clone, Copy)]
struct Connections {
    closing: bool,
    active: usize,
}

#[derive(Default)]
struct Series {
    count: [u128; 3],
    cost: u128,
    buckets: [u128; BUCKETS_MS.len()],
    sum_ms: u128,
}

struct Inner {
    admission: watch::Sender<Admission>,
    max_inflight: usize,
    max_inflight_per_server: usize,
    max_payload_bytes: usize,
    forced: watch::Sender<bool>,
    connections: watch::Sender<Connections>,
    cancelled_count: AtomicUsize,
    otlp_export_failures: AtomicU64,
    series: Mutex<BTreeMap<(String, String), Series>>,
}

#[derive(Clone)]
pub struct Operations(Arc<Inner>);

impl Default for Operations {
    fn default() -> Self {
        Self::with_limits(1024, 256)
    }
}

impl Operations {
    pub fn with_max_inflight(limit: usize) -> Self {
        Self::with_limits(limit, limit)
    }

    pub fn with_limits(max_inflight: usize, max_inflight_per_server: usize) -> Self {
        Self::with_payload_limit(
            max_inflight,
            max_inflight_per_server,
            DEFAULT_MAX_PAYLOAD_BYTES,
        )
    }

    pub fn with_payload_limit(
        max_inflight: usize,
        max_inflight_per_server: usize,
        max_payload_bytes: usize,
    ) -> Self {
        Self(Arc::new(Inner {
            max_payload_bytes,
            max_inflight,
            max_inflight_per_server,
            admission: watch::channel(Admission {
                accepting: true,
                active: 0,
                per_server: BTreeMap::new(),
                rejected: BTreeMap::new(),
            })
            .0,
            forced: watch::channel(false).0,
            connections: watch::channel(Connections {
                closing: false,
                active: 0,
            })
            .0,
            cancelled_count: AtomicUsize::new(0),
            otlp_export_failures: AtomicU64::new(0),
            series: Mutex::new(BTreeMap::new()),
        }))
    }
}

pub struct InflightCall(Operations, Arc<str>);

impl Drop for InflightCall {
    fn drop(&mut self) {
        self.0.0.admission.send_modify(|state| {
            state.active -= 1;
            if let Some(active) = state.per_server.get_mut(&self.1) {
                *active -= 1;
                if *active == 0 {
                    state.per_server.remove(&self.1);
                }
            }
        });
    }
}

pub(crate) struct ConnectionGuard(Operations);

impl ConnectionGuard {
    pub(crate) async fn closing(&self) {
        let mut connections = self.0.0.connections.subscribe();
        let _ = connections.wait_for(|state| state.closing).await;
    }
}

impl Drop for ConnectionGuard {
    fn drop(&mut self) {
        self.0.0.connections.send_modify(|state| state.active -= 1);
    }
}

impl Operations {
    pub(crate) fn max_payload_bytes(&self) -> usize {
        self.0.max_payload_bytes
    }

    pub(crate) fn enter_connection(&self) -> Option<ConnectionGuard> {
        self.0
            .connections
            .send_if_modified(|state| {
                if state.closing {
                    return false;
                }
                state.active += 1;
                true
            })
            .then(|| ConnectionGuard(self.clone()))
    }

    pub fn connections(&self) -> usize {
        self.0.connections.borrow().active
    }

    pub fn close_connections(&self) {
        self.0.connections.send_modify(|state| state.closing = true);
    }

    pub async fn wait_connections_closed(&self) {
        let mut connections = self.0.connections.subscribe();
        let _ = connections.wait_for(|state| state.active == 0).await;
    }

    pub fn enter(&self) -> Option<InflightCall> {
        self.enter_for("_unspecified").ok()
    }

    pub fn enter_for(&self, server: &str) -> Result<InflightCall, AdmissionRejection> {
        self.admit(server, true)?;
        Ok(InflightCall(self.clone(), Arc::from(server)))
    }

    pub fn check_admission(&self, server: &str) -> Result<(), AdmissionRejection> {
        self.admit(server, false)
    }

    fn admit(&self, server: &str, reserve: bool) -> Result<(), AdmissionRejection> {
        let mut outcome = Ok(());
        self.0.admission.send_if_modified(|state| {
            let rejection = if !state.accepting {
                Some(AdmissionRejection::ShuttingDown)
            } else if state.active >= self.0.max_inflight {
                Some(AdmissionRejection::GlobalLimit)
            } else if state.per_server.get(server).copied().unwrap_or(0)
                >= self.0.max_inflight_per_server
            {
                Some(AdmissionRejection::PerServerLimit)
            } else {
                None
            };
            if let Some(reason) = rejection {
                let key = (Arc::from(server), reason);
                let count = state.rejected.entry(key).or_default();
                *count = count.saturating_add(1);
                outcome = Err(reason);
                true
            } else if reserve {
                state.active += 1;
                *state.per_server.entry(Arc::from(server)).or_default() += 1;
                true
            } else {
                false
            }
        });
        outcome
    }

    pub fn accepting(&self) -> bool {
        self.0.admission.borrow().accepting
    }

    pub fn inflight(&self) -> usize {
        self.0.admission.borrow().active
    }

    pub fn stop_accepting(&self) {
        self.0
            .admission
            .send_modify(|state| state.accepting = false);
    }

    pub fn force_cancel(&self) -> usize {
        self.stop_accepting();
        let active = self.inflight();
        self.0.forced.send_replace(true);
        active
    }

    pub(crate) fn note_cancelled(&self) {
        self.0.cancelled_count.fetch_add(1, Ordering::Relaxed);
    }

    pub fn cancelled_count(&self) -> usize {
        self.0.cancelled_count.load(Ordering::Relaxed)
    }

    pub async fn cancelled(&self) {
        let mut forced = self.0.forced.subscribe();
        let _ = forced.wait_for(|forced| *forced).await;
    }

    pub async fn wait_idle(&self) {
        let mut admission = self.0.admission.subscribe();
        let _ = admission.wait_for(|state| state.active == 0).await;
    }

    pub(crate) fn record(&self, event: &CostEvent) {
        let Ok(mut series) = self.0.series.lock() else {
            tracing::warn!(server_name = %event.server_name, "metrics series lock unavailable");
            return;
        };
        let key = (event.server_name.clone(), event.tool_name.clone());
        let key = if series.contains_key(&key) || series.len() < SERIES_LIMIT {
            key
        } else {
            ("_other".into(), "_other".into())
        };
        let value = series.entry(key).or_default();
        let idx = match event.status {
            CallStatus::Ok => 0,
            CallStatus::Error => 1,
            CallStatus::Timeout => 2,
        };
        value.count[idx] = value.count[idx].saturating_add(1);
        if let Ok(cost) = u128::try_from(event.cost_micro_cents) {
            value.cost = value.cost.saturating_add(cost);
        }
        value.sum_ms = value.sum_ms.saturating_add(u128::from(event.latency_ms));
        for (index, bound) in BUCKETS_MS.iter().enumerate() {
            if event.latency_ms <= *bound {
                value.buckets[index] = value.buckets[index].saturating_add(1);
            }
        }
    }

    pub fn record_otlp_export_failure(&self) {
        let _ =
            self.0
                .otlp_export_failures
                .try_update(Ordering::Relaxed, Ordering::Relaxed, |count| {
                    Some(count.saturating_add(1))
                });
    }

    pub fn otlp_export_failures(&self) -> u64 {
        self.0.otlp_export_failures.load(Ordering::Relaxed)
    }

    pub fn prometheus(&self) -> String {
        let mut output = String::new();
        let _ = writeln!(
            output,
            "# TYPE mcp_lens_inflight_requests gauge\nmcp_lens_inflight_requests {}",
            self.inflight()
        );
        let _ = writeln!(
            output,
            "# TYPE mcp_lens_otlp_export_failures_total counter\nmcp_lens_otlp_export_failures_total {}",
            self.otlp_export_failures()
        );
        output.push_str("# TYPE mcp_lens_admission_rejected_total counter\n");
        {
            let admission = self.0.admission.borrow();
            for ((server, reason), count) in &admission.rejected {
                let _ = writeln!(
                    output,
                    "mcp_lens_admission_rejected_total{{server=\"{}\",reason=\"{}\"}} {count}",
                    escape(server),
                    reason.reason()
                );
            }
        }
        let mut calls = String::from("# TYPE mcp_lens_tool_calls_total counter\n");
        let mut costs = String::from("# TYPE mcp_lens_cost_micro_cents_total counter\n");
        let mut durations = String::from("# TYPE mcp_lens_request_duration_seconds histogram\n");
        if let Ok(series) = self.0.series.lock() {
            for ((server, tool), value) in series.iter() {
                let labels = format!("server=\"{}\",tool=\"{}\"", escape(server), escape(tool));
                let total = value
                    .count
                    .iter()
                    .copied()
                    .fold(0u128, u128::saturating_add);
                for (status, count) in ["ok", "error", "timeout"].into_iter().zip(value.count) {
                    let _ = writeln!(
                        calls,
                        "mcp_lens_tool_calls_total{{{labels},status=\"{status}\"}} {count}"
                    );
                }
                let _ = writeln!(
                    costs,
                    "mcp_lens_cost_micro_cents_total{{{labels}}} {}",
                    value.cost
                );
                for (bound, count) in BUCKETS_MS.iter().zip(value.buckets) {
                    let _ = writeln!(
                        durations,
                        "mcp_lens_request_duration_seconds_bucket{{{labels},le=\"{}\"}} {count}",
                        seconds(u128::from(*bound))
                    );
                }
                let _ = writeln!(
                    durations,
                    "mcp_lens_request_duration_seconds_bucket{{{labels},le=\"+Inf\"}} {total}"
                );
                let _ = writeln!(
                    durations,
                    "mcp_lens_request_duration_seconds_count{{{labels}}} {total}"
                );
                let _ = writeln!(
                    durations,
                    "mcp_lens_request_duration_seconds_sum{{{labels}}} {}",
                    seconds(value.sum_ms)
                );
            }
        }
        output.push_str(&calls);
        output.push_str(&costs);
        output.push_str(&durations);
        output
    }
}

fn escape(value: &str) -> String {
    value
        .replace('\\', "\\\\")
        .replace('\n', "\\n")
        .replace('"', "\\\"")
}

fn seconds(ms: u128) -> String {
    format!("{}.{:03}", ms / 1000, ms % 1000)
}

#[cfg(test)]
mod connection_tests {
    use super::*;

    #[tokio::test]
    async fn closing_tracks_all_connections_and_prevents_new_ones() {
        let operations = Operations::default();
        let first = operations.enter_connection().unwrap();
        let second = operations.enter_connection().unwrap();
        assert_eq!(operations.connections(), 2);
        operations.close_connections();
        assert!(operations.enter_connection().is_none());
        first.closing().await;
        second.closing().await;
        drop(first);
        assert_eq!(operations.connections(), 1);
        let mut closed = Box::pin(operations.wait_connections_closed());
        assert!(futures::poll!(&mut closed).is_pending());
        drop(second);
        closed.await;
        assert_eq!(operations.connections(), 0);
    }
}

#[cfg(test)]
mod admission_tests {
    use super::*;

    #[test]
    fn limits_and_shutdown_have_distinct_reasons_and_release_on_drop() {
        let operations = Operations::with_limits(2, 1);
        let first = operations.enter_for("fs").unwrap();
        assert_eq!(
            operations.enter_for("fs").err(),
            Some(AdmissionRejection::PerServerLimit)
        );
        let second = operations.enter_for("db").unwrap();
        assert_eq!(
            operations.enter_for("other").err(),
            Some(AdmissionRejection::GlobalLimit)
        );
        assert_eq!(operations.inflight(), 2);
        drop(first);
        assert_eq!(operations.inflight(), 1);
        let replacement = operations.enter_for("fs").unwrap();
        operations.stop_accepting();
        assert_eq!(
            operations.enter_for("fs").err(),
            Some(AdmissionRejection::ShuttingDown)
        );
        drop(second);
        drop(replacement);
        assert_eq!(operations.inflight(), 0);
        let metrics = operations.prometheus();
        for (server, reason) in [
            ("fs", "per_server_limit"),
            ("other", "global_limit"),
            ("fs", "shutting_down"),
        ] {
            assert!(metrics.contains(&format!(
                "mcp_lens_admission_rejected_total{{server=\"{server}\",reason=\"{reason}\"}} 1"
            )));
        }
    }

    #[test]
    fn concurrent_admission_never_exceeds_global_or_server_cap() {
        let operations = Operations::with_limits(3, 2);
        let start = std::sync::Barrier::new(13);
        let admitted = std::sync::Barrier::new(13);
        let release = std::sync::Barrier::new(13);
        std::thread::scope(|scope| {
            let mut threads = Vec::new();
            for index in 0..12 {
                let (start, admitted, release, operations) =
                    (&start, &admitted, &release, &operations);
                threads.push(scope.spawn(move || {
                    start.wait();
                    let guard = operations.enter_for(if index % 2 == 0 { "fs" } else { "db" });
                    admitted.wait();
                    release.wait();
                    guard.is_ok()
                }));
            }
            start.wait();
            admitted.wait();
            let count = operations.inflight();
            let per_server = operations.0.admission.borrow().per_server.clone();
            release.wait();
            let successful = threads
                .into_iter()
                .map(|thread| thread.join().unwrap())
                .filter(|success| *success)
                .count();
            assert_eq!(count, 3);
            assert_eq!(successful, 3);
            assert!(per_server.values().all(|count| *count <= 2));
        });
        assert_eq!(operations.inflight(), 0);
    }

    #[test]
    fn global_only_constructor_honors_requested_limit() {
        let operations = Operations::with_max_inflight(300);
        let guards = (0..300)
            .map(|_| operations.enter().unwrap())
            .collect::<Vec<_>>();
        assert_eq!(operations.inflight(), 300);
        assert_eq!(
            operations.enter_for("another").err(),
            Some(AdmissionRejection::GlobalLimit)
        );
        drop(guards);
        assert_eq!(operations.inflight(), 0);
    }

    #[test]
    fn preflight_does_not_reserve_capacity() {
        let operations = Operations::with_max_inflight(1);
        assert_eq!(operations.check_admission("fs"), Ok(()));
        assert_eq!(operations.inflight(), 0);
        let guard = operations.enter_for("fs").unwrap();
        assert_eq!(
            operations.check_admission("db"),
            Err(AdmissionRejection::GlobalLimit)
        );
        drop(guard);
        assert_eq!(operations.check_admission("db"), Ok(()));
        assert_eq!(operations.inflight(), 0);
    }
}
