use axum::{
    extract::{Path, State},
    http::StatusCode,
    response::IntoResponse,
    Json,
};
use chrono::Utc;
use tracing::warn;
use uuid::Uuid;

use super::{SessionDetail, UserRequestWithSession};
use crate::app_ctx::{PlanTriggerTx, Roster, SimRead};
use crate::controller::user_request::CreateUserRequestParams;
use crate::entities::user_request::SessionType;
use crate::services::request_submission::{self, SubmitError};
use crate::state::AppState;

/// GET /user-requests — list all user requests with embedded session details.
pub async fn get_requests(State(state): State<AppState>) -> impl IntoResponse {
    let requests = state.user_requests().await;
    // The whole queue: each request resolves to the session it owns, by id. Matching
    // against one global session meant that with several queued, only whichever
    // happened to be stored could ever be shown - the rest reported no session at all.
    // Every EV's queue and every heater's target (W4); a session id is unique across them.
    let ev: Vec<_> = state
        .ev_sessions()
        .await
        .into_values()
        .flat_map(|q| q.iter().cloned().collect::<Vec<_>>())
        .collect();
    let heater: Vec<_> = state.heater_targets().await.into_values().collect();
    let loads = state.shiftable_loads().await;

    let enriched: Vec<UserRequestWithSession> = requests
        .into_iter()
        .map(|req| {
            let session = req.session_id.and_then(|sid| {
                match req.session_type {
                    Some(SessionType::Ev) => ev
                        .iter()
                        .find(|s| s.id == sid)
                        .cloned()
                        .map(SessionDetail::Ev),
                    Some(SessionType::Heater) => heater
                        .iter()
                        .find(|t| t.id == sid)
                        .cloned()
                        .map(SessionDetail::Heater),
                    Some(SessionType::ShiftableLoad) => loads
                        .iter()
                        .find(|l| l.id == sid)
                        .cloned()
                        .map(SessionDetail::ShiftableLoad),
                    None => {
                        // Legacy: try all session types by id match
                        if let Some(s) = ev.iter().find(|s| s.id == sid) {
                            return Some(SessionDetail::Ev(s.clone()));
                        }
                        if let Some(t) = heater.iter().find(|t| t.id == sid) {
                            return Some(SessionDetail::Heater(t.clone()));
                        }
                        loads
                            .iter()
                            .find(|l| l.id == sid)
                            .cloned()
                            .map(SessionDetail::ShiftableLoad)
                    }
                }
            });
            UserRequestWithSession {
                request: req,
                session,
            }
        })
        .collect();

    Json(enriched)
}

/// POST /user-requests — create a user energy task request (shiftable load, EV or heater;
/// `services::request_submission::submit` decides which).
pub async fn post_requests(
    State(state): State<AppState>,
    State(roster): State<Roster>,
    State(sim_read): State<SimRead>,
    State(trigger_tx): State<PlanTriggerTx>,
    Json(body): Json<CreateUserRequestParams>,
) -> impl IntoResponse {
    let submitted = request_submission::submit(
        body,
        Utc::now(),
        &state,
        roster.as_ref(),
        sim_read.as_ref(),
        &trigger_tx,
    )
    .await;
    match submitted {
        Ok(user_req) => (StatusCode::CREATED, Json(user_req)).into_response(),
        Err(e) => {
            warn!("POST /user-requests refused: {e}");
            submit_error_response(e)
        }
    }
}

/// An EV clash keeps its 409 wire contract (`ev_conflict::conflict_response`); a duplicate
/// shiftable load is 409; everything else the request got wrong is 422.
fn submit_error_response(e: SubmitError) -> axum::response::Response {
    use crate::routes::error::error_response as error;
    match e {
        SubmitError::Request(e) => super::ev_conflict::conflict_response(&e)
            .unwrap_or_else(|| error(StatusCode::UNPROCESSABLE_ENTITY, e.to_string())),
        SubmitError::Duplicate(msg) => error(StatusCode::CONFLICT, msg),
        SubmitError::Invalid(_) | SubmitError::UnrecognisedAsset => {
            error(StatusCode::UNPROCESSABLE_ENTITY, e.to_string())
        }
    }
}

/// DELETE /user-requests/:id — cancel a user request and clear any linked device session.
pub async fn delete_request(
    State(state): State<AppState>,
    State(roster): State<Roster>,
    State(trigger_tx): State<PlanTriggerTx>,
    Path(id): Path<Uuid>,
) -> impl IntoResponse {
    let cancelled = request_submission::cancel_and_announce(
        id,
        Utc::now(),
        &state,
        roster.as_ref(),
        &trigger_tx,
    )
    .await;
    match cancelled {
        Ok(_) => StatusCode::NO_CONTENT.into_response(),
        Err(e) => {
            let (status, body) = e.into();
            (status, body).into_response()
        }
    }
}
