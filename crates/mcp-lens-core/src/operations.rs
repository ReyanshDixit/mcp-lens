use crate::cost::{CallStatus, CostEvent};
use std::{
    collections::BTreeMap,
    fmt::Write,
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
};
use tokio::sync::watch;

const BUCKETS_MS: [u64; 12] = [5, 10, 25, 50, 100, 250, 500, 1000, 2500, 5000, 10000, 30000];
const SERIES_LIMIT: usize = 1024;

#[derive(Clone, Copy)]
struct Admission {
    accepting: bool,
    active: usize,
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
    forced: watch::Sender<bool>,
    connections: watch::Sender<Connections>,
    cancelled_count: AtomicUsize,
    series: Mutex<BTreeMap<(String, String), Series>>,
}

#[derive(Clone)]
pub struct Operations(Arc<Inner>);

impl Default for Operations {
    fn default() -> Self {
        Self(Arc::new(Inner {
            admission: watch::channel(Admission {
                accepting: true,
                active: 0,
            })
            .0,
            forced: watch::channel(false).0,
            connections: watch::channel(Connections {
                closing: false,
                active: 0,
            })
            .0,
            cancelled_count: AtomicUsize::new(0),
            series: Mutex::new(BTreeMap::new()),
        }))
    }
}

pub struct InflightCall(Operations);

impl Drop for InflightCall {
    fn drop(&mut self) {
        self.0.0.admission.send_modify(|state| state.active -= 1);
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
        self.0
            .admission
            .send_if_modified(|state| {
                if !state.accepting {
                    return false;
                }
                state.active += 1;
                true
            })
            .then(|| InflightCall(self.clone()))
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

    pub fn prometheus(&self) -> String {
        let mut output = String::new();
        let _ = writeln!(
            output,
            "# TYPE mcp_lens_inflight_requests gauge\nmcp_lens_inflight_requests {}",
            self.inflight()
        );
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
