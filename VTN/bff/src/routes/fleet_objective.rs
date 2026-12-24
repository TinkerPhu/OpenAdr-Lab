//! Commanding the fleet's objective (openspec `opportunistic-objective` D10, `fleet-steering-page`
//! D5): one VEN, a group, or every VEN. Who is commanded is decided by `fleet_command`; these routes
//! only translate its answer and its refusals to HTTP.

use axum::{extract::State, http::StatusCode, Json};
use chrono::Utc;
use serde::Deserialize;
use serde_json::json;

use crate::AppCtx;

/// The body of both objective commands: an objective's name, or `null` to release the fleet's
/// command (the VEN goes back to its profile objective).
#[derive(Debug, Deserialize)]
pub struct ObjectiveBody {
    pub objective: Option<String>,
    /// For the fleet command only: the group of VENs it goes to; absent or empty is every VEN.
    #[serde(default)]
    pub vens: Option<Vec<String>>,
}

fn refused(r: crate::fleet_command::CommandRefused) -> (StatusCode, Json<serde_json::Value>) {
    use crate::fleet_command::CommandRefused::*;
    let status = match r {
        UnknownVen(_) => StatusCode::NOT_FOUND,
        ObjectivesUnknown(_) => StatusCode::CONFLICT,
        NotAccepted { .. } => StatusCode::BAD_REQUEST,
    };
    (status, Json(json!({"error": r.message()})))
}

fn commands(
    ctx: &AppCtx,
) -> Result<
    std::sync::Arc<dyn crate::fleet_command::CommandPublisher>,
    (StatusCode, Json<serde_json::Value>),
> {
    ctx.fleet_commands.clone().ok_or((
        StatusCode::SERVICE_UNAVAILABLE,
        Json(json!({"error": "no fleet broker is configured"})),
    ))
}

/// `PUT /api/fleet/vens/:ven/objective` — command one VEN's objective, or release it.
pub async fn put_ven_objective(
    State(ctx): State<AppCtx>,
    axum::extract::Path(ven): axum::extract::Path<String>,
    Json(body): Json<ObjectiveBody>,
) -> Result<Json<serde_json::Value>, (StatusCode, Json<serde_json::Value>)> {
    let publisher = commands(&ctx)?;
    let objective = body.objective.as_deref();
    crate::fleet_command::validate(&*ctx.fleet.read().await, &ven, objective).map_err(refused)?;
    crate::fleet_command::command_ven(
        publisher.as_ref(),
        &ctx.fleet_root,
        &ven,
        objective,
        Utc::now(),
    )
    .map_err(|e| {
        (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({"error": format!("command not published: {e}")})),
        )
    })?;
    Ok(Json(json!({"venName": ven, "objective": body.objective})))
}

/// `PUT /api/fleet/objective` — command every VEN, one at a time
/// (`FLEET_OBJECTIVE_SPACING_S` apart); all or nothing on validation.
pub async fn put_fleet_objective(
    State(ctx): State<AppCtx>,
    Json(body): Json<ObjectiveBody>,
) -> Result<(StatusCode, Json<serde_json::Value>), (StatusCode, Json<serde_json::Value>)> {
    let publisher = commands(&ctx)?;
    let (targets, skipped) = crate::fleet_command::fleet_targets(
        &*ctx.fleet.read().await,
        body.objective.as_deref(),
        body.vens.as_deref().unwrap_or_default(),
    )
    .map_err(refused)?;
    let spacing_s = ctx.config.fleet_objective_spacing_s;
    crate::fleet_command::command_fleet(
        publisher,
        ctx.fleet_root.clone(),
        targets.clone(),
        body.objective.clone(),
        std::time::Duration::from_secs(spacing_s),
    );
    Ok((
        StatusCode::ACCEPTED,
        Json(json!({
            "objective": body.objective,
            "vens": targets,
            // Known VENs that have not said which objectives they accept, so were not commanded.
            "skipped": skipped,
            "spacingSeconds": spacing_s,
        })),
    ))
}
