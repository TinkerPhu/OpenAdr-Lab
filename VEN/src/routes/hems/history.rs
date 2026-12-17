//! WP1.4 — read routes over the persistent `HistoryPort` store (Phase 1, A-1).
//! Distinct from `/history/:asset_id` (routes/assets.rs), which serves the
//! live in-memory ring buffer — these serve the SQLite-backed archive.
use axum::{
    extract::{Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};
use chrono::{DateTime, Utc};
use serde::Deserialize;
use std::str::FromStr;
use std::sync::Arc;

use crate::app_ctx::History;
use crate::controller::HistoryPort;
use crate::entities::history::ForecastLeadKind;

/// Requests spanning more than this many days are rejected — bounds response size.
const MAX_RANGE_DAYS: i64 = 7;

#[derive(Deserialize)]
pub struct HistoryRangeParams {
    pub from: Option<String>,
    pub to: Option<String>,
    pub asset_id: Option<String>,
}

use crate::routes::error::error_response as error;

/// Run one blocking store query off the async runtime. A query that fails, or whose task
/// panics, is the 500 response to answer with: every route over the store reports it the same
/// way, and none may show it as an empty result.
pub(super) async fn run_query<T: Send + 'static>(
    query: impl FnOnce() -> Result<T, crate::entities::DomainError> + Send + 'static,
) -> Result<T, axum::response::Response> {
    match tokio::task::spawn_blocking(query).await {
        Ok(Ok(rows)) => Ok(rows),
        Ok(Err(e)) => Err(error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string())),
        Err(e) => Err(error(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("task panicked: {e}"),
        )),
    }
}

/// `run_query`, with the rows answered as the JSON body.
async fn json_rows<T: serde::Serialize + Send + 'static>(
    query: impl FnOnce() -> Result<T, crate::entities::DomainError> + Send + 'static,
) -> axum::response::Response {
    match run_query(query).await {
        Ok(rows) => Json(rows).into_response(),
        Err(response) => response,
    }
}

/// Resolve and validate the `[from, to)` window: `to` defaults to now, `from`
/// defaults to `to - MAX_RANGE_DAYS`; any explicit range over the cap, or with
/// `from >= to`, is rejected with 400. Error side is a cheap `(StatusCode,
/// String)` rather than a full `Response` — keeps this `Result` small enough
/// that clippy's `result_large_err` doesn't fire; callers build the actual
/// response via `error()`.
fn resolve_range(
    params: &HistoryRangeParams,
) -> Result<(DateTime<Utc>, DateTime<Utc>), (StatusCode, String)> {
    let to = match &params.to {
        Some(s) => s
            .parse::<DateTime<Utc>>()
            .map_err(|_| (StatusCode::BAD_REQUEST, format!("invalid `to`: {s}")))?,
        None => Utc::now(),
    };
    let from = match &params.from {
        Some(s) => s
            .parse::<DateTime<Utc>>()
            .map_err(|_| (StatusCode::BAD_REQUEST, format!("invalid `from`: {s}")))?,
        None => to - chrono::Duration::days(MAX_RANGE_DAYS),
    };
    if from >= to {
        return Err((
            StatusCode::BAD_REQUEST,
            "`from` must be before `to`".to_string(),
        ));
    }
    if to - from > chrono::Duration::days(MAX_RANGE_DAYS) {
        return Err((
            StatusCode::BAD_REQUEST,
            format!("range exceeds the {MAX_RANGE_DAYS}-day cap"),
        ));
    }
    Ok((from, to))
}

/// A refused history request: the status and message `error` answers with. Kept small (not a
/// built `Response`) so returning it in a `Result` stays cheap (clippy `result_large_err`).
pub struct Refused(StatusCode, String);

impl IntoResponse for Refused {
    fn into_response(self) -> Response {
        error(self.0, self.1)
    }
}

/// The store and the `[from, to)` window a history route reads.
struct StoreWindow {
    history: Arc<dyn HistoryPort>,
    from: DateTime<Utc>,
    to: DateTime<Utc>,
}

/// The store and the `[from, to)` window every history route starts from: 503 when the store is
/// disabled, 400 for a window `resolve_range` refuses.
fn store_and_window(
    history: History,
    from: &Option<String>,
    to: &Option<String>,
) -> Result<StoreWindow, Refused> {
    let Some(history) = history else {
        return Err(Refused(
            StatusCode::SERVICE_UNAVAILABLE,
            "history store disabled".into(),
        ));
    };
    let params = HistoryRangeParams {
        from: from.clone(),
        to: to.clone(),
        asset_id: None,
    };
    let (from, to) = resolve_range(&params).map_err(|(status, msg)| Refused(status, msg))?;
    Ok(StoreWindow { history, from, to })
}

macro_rules! history_range_route {
    ($fn_name:ident, $query:ident) => {
        pub async fn $fn_name(
            State(history): State<History>,
            Query(params): Query<HistoryRangeParams>,
        ) -> Result<Response, Refused> {
            let StoreWindow { history, from, to } =
                store_and_window(history, &params.from, &params.to)?;
            Ok(json_rows(move || history.$query(from, to)).await)
        }
    };
}

// GET /history/grid?from=&to= — 1-minute grid samples in `[from, to)`.
history_range_route!(get_history_grid, query_grid);

/// Default/max page size for the paginated event/report routes below — bounds
/// response size independent of `MAX_RANGE_DAYS`, since a short time range can
/// still hold an unbounded number of rows (e.g. many active events each on a
/// short `report_interval_s`).
const DEFAULT_PAGE_LIMIT: u32 = 200;
const MAX_PAGE_LIMIT: u32 = 1000;

#[derive(Deserialize)]
pub struct HistoryPageParams {
    pub from: Option<String>,
    pub to: Option<String>,
    pub limit: Option<u32>,
    pub offset: Option<u32>,
}

fn resolve_page(params: &HistoryPageParams) -> (u32, u32) {
    let limit = params
        .limit
        .unwrap_or(DEFAULT_PAGE_LIMIT)
        .clamp(1, MAX_PAGE_LIMIT);
    (limit, params.offset.unwrap_or(0))
}

macro_rules! history_page_route {
    ($fn_name:ident, $query:ident) => {
        pub async fn $fn_name(
            State(history): State<History>,
            Query(params): Query<HistoryPageParams>,
        ) -> Result<Response, Refused> {
            let StoreWindow { history, from, to } =
                store_and_window(history, &params.from, &params.to)?;
            let (limit, offset) = resolve_page(&params);
            Ok(json_rows(move || history.$query(from, to, limit, offset)).await)
        }
    };
}

// GET /history/events?from=&to=&limit=&offset= — OpenADR events received in
// `[from, to)`, paginated (default/max page size above).
history_page_route!(get_history_events, query_events);
// GET /history/reports?from=&to=&limit=&offset= — OpenADR reports sent in
// `[from, to)`, paginated the same way as `get_history_events`.
history_page_route!(get_history_reports, query_reports);

/// GET /history/ticks?from=&to=&asset_id= — 1-minute per-asset samples in
/// `[from, to)`, optionally filtered to one asset.
pub async fn get_history_ticks(
    State(history): State<History>,
    Query(params): Query<HistoryRangeParams>,
) -> Result<Response, Refused> {
    let StoreWindow { history, from, to } = store_and_window(history, &params.from, &params.to)?;
    let asset_id = params.asset_id.clone();
    Ok(json_rows(move || history.query_ticks(from, to, asset_id.as_deref())).await)
}

#[derive(Deserialize)]
pub struct ForecastAccuracyParams {
    pub from: Option<String>,
    pub to: Option<String>,
    pub asset_id: Option<String>,
    pub lead_kind: Option<String>,
}

/// GET /history/forecast-accuracy?from=&to=&asset_id=&lead_kind= — near/far forecast samples
/// (predicted, and actual once reconciled) in `[from, to)`, optionally filtered to one asset
/// and/or lead kind. See `docs/architecture/VEN_ARCHITECTURE.md` §4.9a.
pub async fn get_history_forecast_accuracy(
    State(history): State<History>,
    Query(params): Query<ForecastAccuracyParams>,
) -> Result<Response, Refused> {
    let StoreWindow { history, from, to } = store_and_window(history, &params.from, &params.to)?;
    let lead_kind = (params.lead_kind.as_deref().map(ForecastLeadKind::from_str))
        .transpose()
        .map_err(|msg| Refused(StatusCode::BAD_REQUEST, msg))?;
    let asset_id = params.asset_id.clone();
    Ok(
        json_rows(move || {
            history.query_forecast_accuracy(from, to, asset_id.as_deref(), lead_kind)
        })
        .await,
    )
}

/// GET /history/plans?from=&to= — one row per plan cycle (solve time, solver outcome, MIP-gap
/// proxy, cost/warning summary) in `[from, to)`. See `docs/architecture/VEN_ARCHITECTURE.md`
/// §4.9a and `entities::history::PlanHistorySample` (GB-25).
pub async fn get_history_plans(
    State(history): State<History>,
    Query(params): Query<HistoryRangeParams>,
) -> Result<Response, Refused> {
    let StoreWindow { history, from, to } = store_and_window(history, &params.from, &params.to)?;
    Ok(json_rows(move || history.query_plan_history(from, to)).await)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ts(secs: i64) -> DateTime<Utc> {
        use chrono::TimeZone;
        Utc.timestamp_opt(secs, 0).unwrap()
    }

    #[test]
    fn store_and_window_answers_503_when_the_store_is_disabled() {
        let err = store_and_window(None, &None, &None)
            .err()
            .expect("disabled store must refuse");
        assert_eq!(err.0, StatusCode::SERVICE_UNAVAILABLE);
    }

    #[test]
    fn store_and_window_answers_400_for_a_refused_window() {
        let store: Arc<dyn HistoryPort> =
            Arc::new(crate::services::test_support::mock_history_port::MockHistoryPort::new());
        let (from, to) = (
            Some("2026-01-02T00:00:00Z".to_string()),
            Some("2026-01-01T00:00:00Z".to_string()),
        );
        let err = store_and_window(Some(store), &from, &to)
            .err()
            .expect("from after to must refuse");
        assert_eq!(err.0, StatusCode::BAD_REQUEST);
    }

    #[test]
    fn test_resolve_range_defaults_to_last_max_range_days() {
        let params = HistoryRangeParams {
            from: None,
            to: None,
            asset_id: None,
        };
        let (from, to) = resolve_range(&params).unwrap();
        let span = to - from;
        assert_eq!(span, chrono::Duration::days(MAX_RANGE_DAYS));
    }

    #[test]
    fn test_resolve_range_explicit_window_within_cap_is_ok() {
        let params = HistoryRangeParams {
            from: Some(ts(0).to_rfc3339()),
            to: Some(ts(3600).to_rfc3339()),
            asset_id: None,
        };
        let (from, to) = resolve_range(&params).unwrap();
        assert_eq!(from, ts(0));
        assert_eq!(to, ts(3600));
    }

    #[test]
    fn test_resolve_range_rejects_from_after_to() {
        let params = HistoryRangeParams {
            from: Some(ts(3600).to_rfc3339()),
            to: Some(ts(0).to_rfc3339()),
            asset_id: None,
        };
        assert!(resolve_range(&params).is_err());
    }

    #[test]
    fn test_resolve_range_rejects_span_over_cap() {
        let params = HistoryRangeParams {
            from: Some(ts(0).to_rfc3339()),
            to: Some((ts(0) + chrono::Duration::days(MAX_RANGE_DAYS + 1)).to_rfc3339()),
            asset_id: None,
        };
        assert!(resolve_range(&params).is_err());
    }

    #[test]
    fn test_resolve_page_defaults_to_default_page_limit_and_zero_offset() {
        let params = HistoryPageParams {
            from: None,
            to: None,
            limit: None,
            offset: None,
        };
        assert_eq!(resolve_page(&params), (DEFAULT_PAGE_LIMIT, 0));
    }

    #[test]
    fn test_resolve_page_clamps_limit_to_max_page_limit() {
        let params = HistoryPageParams {
            from: None,
            to: None,
            limit: Some(MAX_PAGE_LIMIT + 500),
            offset: None,
        };
        assert_eq!(resolve_page(&params), (MAX_PAGE_LIMIT, 0));
    }

    #[test]
    fn test_resolve_page_clamps_zero_limit_up_to_one() {
        let params = HistoryPageParams {
            from: None,
            to: None,
            limit: Some(0),
            offset: None,
        };
        assert_eq!(
            resolve_page(&params).0,
            1,
            "a zero limit must not silently return everything"
        );
    }

    #[test]
    fn test_resolve_page_passes_through_an_explicit_offset() {
        let params = HistoryPageParams {
            from: None,
            to: None,
            limit: Some(50),
            offset: Some(400),
        };
        assert_eq!(resolve_page(&params), (50, 400));
    }

    #[test]
    fn test_resolve_range_rejects_unparseable_timestamp() {
        let params = HistoryRangeParams {
            from: Some("not-a-date".to_string()),
            to: None,
            asset_id: None,
        };
        assert!(resolve_range(&params).is_err());
    }

    // `get_history_ticks` returns `Json(rows)` verbatim, so the wire shape of a row is the
    // serialised `TickSample`. The UI tells "not plugged" (0) from "no value" (null) by this
    // field, so it must be present on every row rather than omitted when empty.
    #[test]
    fn history_tick_row_serializes_plugged_on_every_row() {
        let row = |plugged| crate::entities::history::TickSample {
            ts: ts(60),
            asset_id: "ev".into(),
            power_kw: 0.0,
            soc_pct: Some(50.0),
            temperature_c: None,
            generation_limit_kw: None,
            curtailment_source: None,
            plugged,
        };
        let with_value = serde_json::to_value(row(Some(0.25))).unwrap();
        assert_eq!(with_value["plugged"], serde_json::json!(0.25));
        let without = serde_json::to_value(row(None)).unwrap();
        assert!(
            without.as_object().unwrap().contains_key("plugged"),
            "a row without a value still carries the key"
        );
        assert!(without["plugged"].is_null());
    }
}
