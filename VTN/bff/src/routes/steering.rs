//! The steering page's routes: what one published signal did to the plans, and how far the fleet
//! plan has been from what the fleet did. What an effect is and what the accuracy is are decided in
//! `signal_effect` and `plan_accuracy`; these routes read the clock once and translate the answers
//! to HTTP.

use std::collections::BTreeMap;

use axum::{
    extract::{Query, State},
    http::StatusCode,
    Json,
};
use chrono::Utc;
use serde::Deserialize;
use serde_json::{json, Value};
use sqlx::PgPool;

use crate::routes::fleet::ven_list;
use crate::steering_flexibility::Flexibility;
use crate::AppCtx;

pub(crate) type RouteError = (StatusCode, Json<Value>);

pub(crate) fn failed(what: &str, e: anyhow::Error) -> RouteError {
    tracing::warn!(error = %e, "{what} failed");
    (
        StatusCode::BAD_GATEWAY,
        Json(json!({ "error": format!("{what} failed") })),
    )
}

pub(crate) async fn store(ctx: &AppCtx) -> Result<PgPool, RouteError> {
    ctx.fleet_store.read().await.clone().ok_or((
        StatusCode::SERVICE_UNAVAILABLE,
        Json(json!({"error": "the steering store is not connected"})),
    ))
}

#[derive(Debug, Deserialize)]
pub struct VensQuery {
    /// The VENs, comma-separated; absent is every VEN.
    pub vens: Option<String>,
}

/// Every VEN the fleet feed knows, and the flexibility each one last published.
async fn fleet_flexibility(ctx: &AppCtx) -> (Vec<String>, BTreeMap<String, Flexibility>) {
    let fleet = ctx.fleet.read().await;
    let flex = fleet
        .iter()
        .filter_map(|(v, s)| Some((v.clone(), s.flexibility.clone()?)))
        .collect();
    (fleet.keys().cloned().collect(), flex)
}

#[derive(Debug, Deserialize)]
pub struct EffectQuery {
    #[serde(rename = "eventID")]
    pub event_id: String,
    /// When the signal changed (the event's `createdDateTime`, or its last edit); "before" is the
    /// plan each VEN had stored just before this instant.
    pub since: chrono::DateTime<Utc>,
}

/// `GET /api/steering/effect?eventID=&since=`: what one published signal did to the targeted VENs'
/// plans, per VEN, asset and hour, the fleet sum, and its freedom score (`signal_effect::effect`).
pub async fn get_effect(
    State(ctx): State<AppCtx>,
    Query(q): Query<EffectQuery>,
) -> Result<Json<Value>, RouteError> {
    use crate::signal_effect::{effect, Signal};
    let pool = store(&ctx).await?;
    let now = Utc::now();
    let raw = ctx
        .business
        .get_json(&format!("/events/{}", q.event_id), None)
        .await
        .map_err(|e| failed("event read", e))?;
    let event: lab_core::event_timing::OadrEvent = serde_json::from_value(raw).map_err(|e| {
        (
            StatusCode::BAD_GATEWAY,
            Json(json!({ "error": format!("the event cannot be read: {e}") })),
        )
    })?;
    let reader = crate::fleet_signals::payload_reader(&ctx.business).await;
    let pattern = crate::signal_workbench::pattern(&event, &reader).map_err(|e| {
        (
            StatusCode::UNPROCESSABLE_ENTITY,
            Json(json!({ "error": e })),
        )
    })?;
    let intervals: Vec<_> = pattern.iter().map(|i| (i.start, i.end)).collect();
    let limits: Vec<_> = pattern
        .iter()
        .filter_map(|i| {
            let kw = i
                .payloads
                .iter()
                .find(|p| p.payload_type == crate::signal_effect::IMPORT_LIMIT)?
                .value?;
            Some((i.start, i.end, kw))
        })
        .collect();
    let before =
        crate::fleet_plan::latest_plans_at(&pool, q.since - chrono::Duration::milliseconds(1))
            .await
            .map_err(|e| failed("plan read", e))?;
    let after = crate::fleet_plan::latest_plans_at(&pool, now)
        .await
        .map_err(|e| failed("plan read", e))?;
    let (known, flex) = fleet_flexibility(&ctx).await;
    let reached = crate::ven_targets::reached_vens(
        &crate::fleet_signals::event_targets(&event),
        &known,
        &crate::ven_targets::read(&ctx).await,
    );
    let grid = crate::signal_effect::hour_grid(now, crate::signal_effect::EFFECT_HOURS);
    let signal = Signal {
        since: q.since,
        vens: &reached,
        intervals: &intervals,
        limits: &limits,
    };
    Ok(Json(json!(effect(
        &signal, &before, &after, &known, &flex, &grid
    ))))
}

/// `GET /api/fleet/plan-accuracy?vens=`: how far the summed plan of those VENs (absent: every
/// VEN) has been from their measured power, per lead-time band (`plan_accuracy::accuracy`).
pub async fn get_plan_accuracy(
    State(ctx): State<AppCtx>,
    Query(q): Query<VensQuery>,
) -> Result<Json<Value>, RouteError> {
    let pool = store(&ctx).await?;
    let rows = crate::plan_accuracy::load(&pool)
        .await
        .map_err(|e| failed("plan accuracy read", e))?;
    let vens = ven_list(q.vens.as_deref());
    let vens = if vens.is_empty() {
        ctx.fleet.read().await.keys().cloned().collect()
    } else {
        vens
    };
    Ok(Json(json!(crate::plan_accuracy::accuracy(&rows, &vens))))
}

#[cfg(test)]
mod tests {
    use axum::http::{Method, StatusCode};

    use crate::test_support::send;
    use crate::AppCtx;

    #[tokio::test]
    async fn the_steering_routes_need_the_store() {
        for uri in [
            "/api/fleet/plan-accuracy",
            "/api/steering/effect?eventID=e1&since=2026-12-24T10:00:00Z",
        ] {
            let (status, _) = send(AppCtx::for_test(), Method::GET, uri, None).await;
            assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{uri}");
        }
    }
}
