//! The steering page's routes (openspec `fleet-steering-page`): the target curve and its gap to the
//! fleet plan. What a target is, and what the gap is, are decided in `steering_target` and
//! `steering_gap`; these routes read the clock once and translate the answers to HTTP.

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
use crate::steering_gap::{gap, plan_hours, steered_plan, TargetSlot};
use crate::steering_shape::TargetShape;
use crate::steering_target;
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

fn stale(current: steering_target::SteeringTarget) -> RouteError {
    (
        StatusCode::CONFLICT,
        Json(json!({
            "error": "the target was changed elsewhere; reload it and edit again",
            "current": current,
        })),
    )
}

/// `GET /api/steering/target`: the current target (version 0 and no slots if none was saved).
pub async fn get_target(State(ctx): State<AppCtx>) -> Result<Json<Value>, RouteError> {
    let pool = store(&ctx).await?;
    let target = steering_target::load(&pool)
        .await
        .map_err(|e| failed("target read", e))?;
    Ok(Json(json!(target)))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TargetBody {
    /// The version the edit started from (0 for the first save).
    pub expected_version: i64,
    pub slots: Vec<TargetSlot>,
}

/// `PUT /api/steering/target`: save the curve over the version it was edited from; 409 with the
/// current target when another save came first. An empty list clears the target.
pub async fn put_target(
    State(ctx): State<AppCtx>,
    Json(body): Json<TargetBody>,
) -> Result<Json<Value>, RouteError> {
    steering_target::validate(&body.slots)
        .map_err(|e| (StatusCode::BAD_REQUEST, Json(json!({ "error": e }))))?;
    let pool = store(&ctx).await?;
    save(&pool, body.expected_version, &body.slots).await
}

async fn save(
    pool: &PgPool,
    expected: i64,
    slots: &[TargetSlot],
) -> Result<Json<Value>, RouteError> {
    match steering_target::save(pool, expected, slots, Utc::now())
        .await
        .map_err(|e| failed("target save", e))?
    {
        Some(saved) => Ok(Json(json!(saved))),
        None => Err(stale(
            steering_target::load(pool)
                .await
                .map_err(|e| failed("target read", e))?,
        )),
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FromPlanBody {
    pub expected_version: i64,
    /// How many hours the target covers, from the next full hour.
    pub hours: usize,
    /// The steered VENs; empty is every VEN.
    #[serde(default)]
    pub vens: Vec<String>,
    /// The plan as it is (absent), flattened, or capped (`steering_shape::TargetShape`).
    #[serde(default)]
    pub shape: TargetShape,
}

/// `POST /api/steering/target/from-plan`: a new target that starts as the current fleet plan over
/// the steered VENs, hour by hour, optionally flattened or capped (`shape`).
pub async fn target_from_plan(
    State(ctx): State<AppCtx>,
    Json(body): Json<FromPlanBody>,
) -> Result<Json<Value>, RouteError> {
    let pool = store(&ctx).await?;
    let now = Utc::now();
    let known: Vec<String> = ctx.fleet.read().await.keys().cloned().collect();
    let (plan, _) = steered_plan(&pool, &known, &body.vens, now)
        .await
        .map_err(|e| failed("fleet plan query", e))?;
    let slots = steering_target::from_plan(&plan, now, body.hours, body.shape);
    save(&pool, body.expected_version, &slots).await
}

#[derive(Debug, Deserialize)]
pub struct GapQuery {
    /// The steered VENs, comma-separated; absent is every VEN.
    pub vens: Option<String>,
}

/// `GET /api/steering/gap?vens=`: the target against the fleet plan over the steered VENs, hour by
/// hour (`steering_gap::gap`), with the plan itself and the plan on the 48 h steering grid
/// (`planHours`, drawn by the cockpit with or without a target). While no target is stored,
/// `draftTarget` is the plan as an unsaved target, for the editor to open on.
pub async fn get_gap(
    State(ctx): State<AppCtx>,
    Query(q): Query<GapQuery>,
) -> Result<Json<Value>, RouteError> {
    let pool = store(&ctx).await?;
    let now = Utc::now();
    let target = steering_target::load(&pool)
        .await
        .map_err(|e| failed("target read", e))?;
    let known: Vec<String> = ctx.fleet.read().await.keys().cloned().collect();
    let (plan, steered) = steered_plan(&pool, &known, &ven_list(q.vens.as_deref()), now)
        .await
        .map_err(|e| failed("fleet plan query", e))?;
    let gap = gap(&plan, &target.slots, steered);
    let plan_hours = plan_hours(&plan, now, steering_target::MAX_SLOTS, steered);
    // What the editor opens on while no target is stored: the plan as a target, the same slots
    // "Start from the plan" would save. It is never stored by this route.
    let draft_target = if target.slots.is_empty() {
        steering_target::from_plan(&plan, now, steering_target::MAX_SLOTS, TargetShape::Plan)
    } else {
        Vec::new()
    };
    Ok(Json(json!({
        "target": target, "gap": gap, "plan": plan, "planHours": plan_hours,
        "draftTarget": draft_target,
    })))
}

/// `GET /api/steering/flexibility?vens=`: each steered VEN's plan and reach per hour on the 48 h
/// steering grid (`steering_flexibility::hours`): the limits lever's room, and the starting values
/// of the limit events the page publishes (`fleet-cockpit-limits` D4).
pub async fn get_flexibility(
    State(ctx): State<AppCtx>,
    Query(q): Query<GapQuery>,
) -> Result<Json<Value>, RouteError> {
    let pool = store(&ctx).await?;
    let grid = steering_target::hour_grid(Utc::now(), steering_target::MAX_SLOTS);
    let hours = crate::steering_run_store::steering_flexibility(
        &ctx,
        &pool,
        &ven_list(q.vens.as_deref()),
        &grid,
    )
    .await
    .map_err(|e| failed("flexibility", e))?;
    Ok(Json(json!({ "hours": hours })))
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
                .find(|p| p.payload_type == crate::steering_event::IMPORT_LIMIT)?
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
    let (known, flex) = crate::steering_run_store::fleet_flexibility(&ctx).await;
    let reached = crate::ven_targets::reached_vens(
        &crate::fleet_signals::event_targets(&event),
        &known,
        &crate::ven_targets::read(&ctx).await,
    );
    let grid = steering_target::hour_grid(now, steering_target::MAX_SLOTS);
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
    Query(q): Query<GapQuery>,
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
    use serde_json::json;

    use crate::test_support::send;
    use crate::AppCtx;

    #[tokio::test]
    async fn a_target_with_a_gap_between_slots_is_refused_before_the_store() {
        let (status, body) = send(
            AppCtx::for_test(),
            Method::PUT,
            "/api/steering/target",
            Some(json!({
                "expectedVersion": 0,
                "slots": [
                    {"start": "2026-12-24T17:00:00Z", "end": "2026-12-24T18:00:00Z", "targetKw": 40},
                    {"start": "2026-12-24T19:00:00Z", "end": "2026-12-24T20:00:00Z", "targetKw": 40}
                ]
            })),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert!(body["error"]
            .as_str()
            .unwrap()
            .contains("does not start where"));
    }

    #[tokio::test]
    async fn the_steering_routes_need_the_store() {
        for (method, uri, body) in [
            (Method::GET, "/api/steering/target", None),
            (Method::GET, "/api/steering/gap?vens=ven-1", None),
            (Method::GET, "/api/fleet/plan-accuracy", None),
            (
                Method::PUT,
                "/api/steering/target",
                Some(json!({"expectedVersion": 0, "slots": []})),
            ),
            (
                Method::POST,
                "/api/steering/target/from-plan",
                Some(json!({"expectedVersion": 0, "hours": 24})),
            ),
        ] {
            let (status, _) = send(AppCtx::for_test(), method, uri, body).await;
            assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{uri}");
        }
    }
}
