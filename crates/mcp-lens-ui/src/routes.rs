use crate::{UiState, templates};
use axum::{
    extract::{Path, Query, State, rejection::QueryRejection},
    http::{StatusCode, header},
    response::{Html, IntoResponse, Response},
};
use maud::Html as MaudHtml;
use mcp_lens_core::{SpanStore, StorageError, cost::CallStatus};
use mcp_lens_storage_sqlite::{CostEventFilter, CostEventSelection, epoch_millis};
use serde::Deserialize;
use std::{collections::BTreeSet, time::SystemTime};

const TENANT: &str = "default";
const DAY_MS: i64 = 86_400_000;

pub(super) enum UiError {
    Storage(StorageError),
    BadRequest(&'static str),
}

impl From<StorageError> for UiError {
    fn from(error: StorageError) -> Self {
        Self::Storage(error)
    }
}

impl IntoResponse for UiError {
    fn into_response(self) -> Response {
        let (code, message) = match self {
            Self::Storage(error) => {
                tracing::error!(%error, "dashboard storage query failed");
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Unable to load dashboard data",
                )
            }
            Self::BadRequest(message) => (StatusCode::BAD_REQUEST, message),
        };
        render(
            code,
            templates::layout::page(
                "Dashboard error",
                maud::html! { h1 { (message) } a href="/" { "Back to summary" } },
            ),
        )
    }
}

fn dashboard_query<T>(query: Result<Query<T>, QueryRejection>) -> Result<T, UiError> {
    query
        .map(|Query(query)| query)
        .map_err(|_| UiError::BadRequest("Invalid dashboard query"))
}

fn render(code: StatusCode, markup: MaudHtml) -> Response {
    (
        code,
        [
            (header::CACHE_CONTROL, "no-store"),
            (header::CONTENT_SECURITY_POLICY, "default-src 'none'; style-src 'unsafe-inline'; font-src data:; form-action 'self'; base-uri 'none'; frame-ancestors 'none'"),
        ],
        Html(markup.into_string()),
    ).into_response()
}

#[derive(Debug, Default, Deserialize)]
pub(super) struct RangeQuery {
    from: Option<String>,
    to: Option<String>,
}

#[derive(Clone, Copy)]
pub(super) struct TimeRange {
    pub from: i64,
    pub to: i64,
    pub default: bool,
}

fn number(value: &Option<String>, message: &'static str) -> Result<Option<i64>, UiError> {
    value
        .as_deref()
        .filter(|value| !value.is_empty())
        .map(|value| {
            value
                .parse::<i64>()
                .map_err(|_| UiError::BadRequest(message))
        })
        .transpose()
}

impl RangeQuery {
    fn resolve(&self, now: i64) -> Result<TimeRange, UiError> {
        let from = number(&self.from, "from must be Unix epoch milliseconds")?;
        let to = number(&self.to, "to must be Unix epoch milliseconds")?;
        let default = from.is_none() && to.is_none();
        let to = to.unwrap_or(now);
        let from = from.unwrap_or_else(|| to.saturating_sub(DAY_MS));
        if from > to {
            return Err(UiError::BadRequest("from must not be later than to"));
        }
        Ok(TimeRange { from, to, default })
    }
}

pub(super) fn chart_bucket_ms(range: TimeRange) -> i64 {
    let span = i128::from(range.to) - i128::from(range.from);
    if span <= 3_600_000 {
        60_000
    } else if span <= i128::from(DAY_MS) {
        300_000
    } else if span <= 7 * i128::from(DAY_MS) {
        3_600_000
    } else {
        DAY_MS
    }
}

pub(super) fn sort_cost(rows: &mut [(String, i128)]) {
    rows.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
}

pub(super) fn total_cost(rows: &[(String, i128)]) -> Result<i128, UiError> {
    rows.iter()
        .try_fold(0_i128, |sum, (_, cost)| sum.checked_add(*cost))
        .ok_or_else(|| {
            UiError::Storage(StorageError(Box::new(std::io::Error::other(
                "cost total exceeds i128",
            ))))
        })
}

pub(super) async fn summary(
    State(state): State<UiState>,
    query: Result<Query<RangeQuery>, QueryRejection>,
) -> Result<Response, UiError> {
    let query = dashboard_query(query)?;
    let range = query.resolve(epoch_millis(SystemTime::now())?)?;
    let metrics = state
        .store
        .metrics_summary(TENANT, range.from, range.to)
        .await?;
    let mut tools = Vec::new();
    for (server, _) in state
        .store
        .cost_summary_by_server(TENANT, range.from, range.to)
        .await?
    {
        for (tool, cost) in state
            .store
            .cost_summary_by_tool(TENANT, &server, range.from, range.to)
            .await?
        {
            tools.push((server.clone(), tool, cost));
        }
    }
    tools.sort_by(|a, b| {
        b.2.cmp(&a.2)
            .then_with(|| a.0.cmp(&b.0))
            .then_with(|| a.1.cmp(&b.1))
    });
    tools.truncate(5);
    let bucket_ms = chart_bucket_ms(range);
    let series = state
        .store
        .cost_timeseries(TENANT, range.from, range.to, bucket_ms)
        .await?;
    let legacy = state.store.summary().await?;
    Ok(render(
        StatusCode::OK,
        templates::summary::render(range, &metrics, &tools, &legacy, &series, bucket_ms),
    ))
}

#[derive(Debug, Default, Deserialize)]
pub(super) struct CallsQuery {
    server: Option<String>,
    tool: Option<String>,
    status: Option<String>,
    from: Option<String>,
    to: Option<String>,
    page: Option<String>,
    per_page: Option<String>,
    trace: Option<String>,
}

#[derive(Clone)]
pub(super) struct CallsParams {
    pub filter: CostEventFilter,
    pub trace_id: Option<String>,
    pub page: i64,
    pub per_page: i64,
    pub offset: i64,
}

fn nonempty(value: Option<String>) -> Option<String> {
    value.filter(|value| !value.is_empty())
}

impl CallsQuery {
    fn resolve(self) -> Result<CallsParams, UiError> {
        let status = match self.status.as_deref().filter(|status| !status.is_empty()) {
            None => None,
            Some("ok") => Some(CallStatus::Ok),
            Some("error") => Some(CallStatus::Error),
            Some("timeout") => Some(CallStatus::Timeout),
            _ => return Err(UiError::BadRequest("status must be ok, error or timeout")),
        };
        let from = number(&self.from, "from must be Unix epoch milliseconds")?;
        let to = number(&self.to, "to must be Unix epoch milliseconds")?;
        if from.zip(to).is_some_and(|(from, to)| from > to) {
            return Err(UiError::BadRequest("from must not be later than to"));
        }
        let page = number(&self.page, "page must be a positive integer")?.unwrap_or(1);
        let per_page = number(&self.per_page, "per_page must be a positive integer")?
            .unwrap_or(50)
            .min(200);
        if page < 1 || per_page < 1 {
            return Err(UiError::BadRequest("page and per_page must be positive"));
        }
        let offset = (page - 1)
            .checked_mul(per_page)
            .ok_or(UiError::BadRequest("page offset is too large"))?;
        Ok(CallsParams {
            filter: CostEventFilter {
                server_name: nonempty(self.server),
                tool_name: nonempty(self.tool),
                status,
                from_timestamp: from,
                to_timestamp: to,
            },
            trace_id: nonempty(self.trace),
            page,
            per_page,
            offset,
        })
    }
}

impl CallsParams {
    pub(super) fn page_url(&self, page: i64) -> String {
        let mut query = url::form_urlencoded::Serializer::new(String::new());
        if let Some(server) = &self.filter.server_name {
            query.append_pair("server", server);
        }
        if let Some(tool) = &self.filter.tool_name {
            query.append_pair("tool", tool);
        }
        if let Some(status) = self.filter.status {
            query.append_pair("status", crate::format::call_status(status));
        }
        if let Some(from) = self.filter.from_timestamp {
            query.append_pair("from", &from.to_string());
        }
        if let Some(to) = self.filter.to_timestamp {
            query.append_pair("to", &to.to_string());
        }
        if let Some(trace) = &self.trace_id {
            query.append_pair("trace", trace);
        }
        query.append_pair("page", &page.to_string());
        query.append_pair("per_page", &self.per_page.to_string());
        format!("/calls?{}", query.finish())
    }
}

pub(super) async fn calls(
    State(state): State<UiState>,
    query: Result<Query<CallsQuery>, QueryRejection>,
) -> Result<Response, UiError> {
    let query = dashboard_query(query)?;
    let params = query.resolve()?;
    let (events, total) = state
        .store
        .list_cost_events(
            TENANT,
            CostEventSelection {
                filter: params.filter.clone(),
                trace_id: params.trace_id.clone(),
            },
            params.per_page,
            params.offset,
        )
        .await?;
    Ok(render(
        StatusCode::OK,
        templates::calls::render(&params, &events, total),
    ))
}

pub(super) async fn call_detail(
    State(state): State<UiState>,
    Path(tool_call_id): Path<String>,
) -> Result<Response, UiError> {
    let Some(event) = state
        .store
        .get_cost_event(&tool_call_id)
        .await?
        .filter(|event| event.tenant_id == TENANT)
    else {
        return Ok(render(
            StatusCode::NOT_FOUND,
            templates::call_detail::not_found(),
        ));
    };
    let task_id = state.store.task_id_for_call(TENANT, &tool_call_id).await?;
    let (spans, trace_link) = match &event.trace_id {
        Some(trace) => {
            let spans = state
                .store
                .span_by_trace_id(trace)
                .await?
                .into_iter()
                .filter(|span| span.tenant_id == TENANT)
                .collect::<Vec<_>>();
            let (_, count) = state
                .store
                .list_cost_events(
                    TENANT,
                    CostEventSelection {
                        filter: CostEventFilter::default(),
                        trace_id: Some(trace.clone()),
                    },
                    0,
                    0,
                )
                .await?;
            (spans, count > 1)
        }
        None => (Vec::new(), false),
    };
    Ok(render(
        StatusCode::OK,
        templates::call_detail::render(&event, &spans, trace_link, task_id.as_deref()),
    ))
}

pub(super) async fn servers(State(state): State<UiState>) -> Result<Response, UiError> {
    let servers = state.store.list_servers().await?;
    Ok(render(StatusCode::OK, templates::servers::render(&servers)))
}

#[derive(Debug, Default, Deserialize)]
pub(super) struct CostQuery {
    from: Option<String>,
    to: Option<String>,
    server: Option<String>,
}

pub(super) async fn cost(
    State(state): State<UiState>,
    query: Result<Query<CostQuery>, QueryRejection>,
) -> Result<Response, UiError> {
    let query = dashboard_query(query)?;
    let range = RangeQuery {
        from: query.from,
        to: query.to,
    }
    .resolve(epoch_millis(SystemTime::now())?)?;
    let mut servers = state
        .store
        .cost_summary_by_server(TENANT, range.from, range.to)
        .await?;
    let mut callers = state
        .store
        .cost_summary_by_caller(TENANT, range.from, range.to)
        .await?;
    let mut tasks = state
        .store
        .cost_summary_by_task(TENANT, range.from, range.to)
        .await?;
    tasks.sort_by(|a, b| {
        b.cost_micro_cents
            .cmp(&a.cost_micro_cents)
            .then_with(|| a.caller_subject.cmp(&b.caller_subject))
            .then_with(|| a.task_id.cmp(&b.task_id))
    });
    let options: BTreeSet<_> = state
        .store
        .list_servers()
        .await?
        .into_iter()
        .map(|server| server.name)
        .chain(servers.iter().map(|(server, _)| server.clone()))
        .collect();
    let selected = nonempty(query.server).or_else(|| options.first().cloned());
    let mut options = options;
    let mut tools = match &selected {
        Some(server) => {
            options.insert(server.clone());
            state
                .store
                .cost_summary_by_tool(TENANT, server, range.from, range.to)
                .await?
        }
        None => Vec::new(),
    };
    sort_cost(&mut servers);
    sort_cost(&mut callers);
    sort_cost(&mut tools);
    let totals = [
        total_cost(&servers)?,
        total_cost(&tools)?,
        total_cost(&callers)?,
    ];
    let breakdowns = [&servers[..], &tools[..], &callers[..]];
    Ok(render(
        StatusCode::OK,
        templates::cost::render(
            range,
            &options,
            selected.as_deref(),
            breakdowns,
            totals,
            &tasks,
        ),
    ))
}
