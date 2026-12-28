//! The advisor's routes (openspec `fleet-steering-page` D9): start a run on the event the page
//! published, accept one suggestion or let N rounds run, stop, undo, and read the run as it
//! stands. One run at a time; its rounds run on a task of their own, so a closed browser does not
//! stop them. What a round does is `steering_run`'s; these routes only start, stop and report.

use std::sync::atomic::Ordering;

use axum::{extract::State, http::StatusCode, Json};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::routes::steering::{failed, store, RouteError};
use crate::steering_run::{self, Run, RunState, StartRequest, MAX_AUTO_ROUNDS};
use crate::steering_run_store::{self as runs, BffPorts};
use crate::AppCtx;

fn refuse(status: StatusCode, msg: &str) -> RouteError {
    (status, Json(json!({ "error": msg })))
}

async fn current(ctx: &AppCtx) -> Result<(BffPorts, Option<Run>), RouteError> {
    let pool = store(ctx).await?;
    let run = runs::latest(&pool)
        .await
        .map_err(|e| failed("steering run read", e))?;
    Ok((
        BffPorts {
            ctx: ctx.clone(),
            pool,
        },
        run,
    ))
}

async fn open_run(ctx: &AppCtx) -> Result<(BffPorts, Run), RouteError> {
    let (ports, run) = current(ctx).await?;
    match run {
        Some(run) if run.state.is_open() => Ok((ports, run)),
        _ => Err(refuse(StatusCode::CONFLICT, "there is no open advisor run")),
    }
}

/// `GET /api/steering/runs/current`: the newest run (or null), and whether a round is running.
pub async fn get_current(State(ctx): State<AppCtx>) -> Result<Json<Value>, RouteError> {
    let (_, run) = current(&ctx).await?;
    Ok(Json(
        json!({ "run": run, "busy": ctx.steering.busy().await }),
    ))
}

/// `POST /api/steering/runs`: start a run on the event the page has just published, steering to
/// the target as it stands now. Refused while another run is open.
pub async fn post_run(
    State(ctx): State<AppCtx>,
    Json(req): Json<StartRequest>,
) -> Result<Json<Value>, RouteError> {
    let _gate = ctx.steering.gate.lock().await;
    let (ports, run) = current(&ctx).await?;
    if run.is_some_and(|r| r.state.is_open()) || ctx.steering.busy().await {
        return Err(refuse(
            StatusCode::CONFLICT,
            "another advisor run is open; stop or undo it first",
        ));
    }
    let target = crate::steering_target::load(&ports.pool)
        .await
        .map_err(|e| failed("target read", e))?;
    if target.slots.is_empty() {
        return Err(refuse(
            StatusCode::BAD_REQUEST,
            "there is no target to steer to",
        ));
    }
    let run = steering_run::start(&ports, req, target.slots)
        .await
        .map_err(|e| {
            refuse(
                StatusCode::BAD_GATEWAY,
                &format!("the run could not start: {e}"),
            )
        })?;
    Ok(Json(json!(run)))
}

/// Run `n` rounds of the open run on a task of its own.
async fn spawn_rounds(ctx: &AppCtx, ports: BffPorts, run: Run, n: usize) {
    ctx.steering.stop.store(false, Ordering::SeqCst);
    let stop = ctx.steering.stop.clone();
    let task = tokio::spawn(async move {
        let id = run.id;
        if let Err(e) = steering_run::run_rounds(&ports, run, n, stop).await {
            tracing::warn!(run = id, error = %e, "advisor round failed");
            // The run as last saved, closed with the reason, so the page does not show it waiting.
            if let Ok(Some(last)) = runs::latest(&ports.pool).await {
                let closed = steering_run::stopped(last, Some(format!("a round failed: {e}")));
                let mut closed = closed;
                let _ = steering_run::save(&ports, &mut closed).await;
            }
        }
    });
    *ctx.steering.task.lock().await = Some(task);
}

/// `POST /api/steering/runs/current/accept`: publish the pending suggestion as one round.
pub async fn post_accept(State(ctx): State<AppCtx>) -> Result<Json<Value>, RouteError> {
    let _gate = ctx.steering.gate.lock().await;
    let (ports, run) = open_run(&ctx).await?;
    if run.state != RunState::Suggesting || ctx.steering.busy().await {
        return Err(refuse(StatusCode::CONFLICT, "a round is already running"));
    }
    spawn_rounds(&ctx, ports, run, 1).await;
    Ok(Json(json!({ "accepted": true })))
}

#[derive(Debug, Deserialize)]
pub struct AutoBody {
    pub rounds: usize,
}

/// `POST /api/steering/runs/current/auto`: let up to `rounds` rounds (1..=10) run by themselves.
pub async fn post_auto(
    State(ctx): State<AppCtx>,
    Json(body): Json<AutoBody>,
) -> Result<Json<Value>, RouteError> {
    if body.rounds == 0 || body.rounds > MAX_AUTO_ROUNDS {
        return Err(refuse(
            StatusCode::BAD_REQUEST,
            &format!("an automatic run has 1 to {MAX_AUTO_ROUNDS} rounds"),
        ));
    }
    let _gate = ctx.steering.gate.lock().await;
    let (ports, mut run) = open_run(&ctx).await?;
    if run.state != RunState::Suggesting || ctx.steering.busy().await {
        return Err(refuse(StatusCode::CONFLICT, "a round is already running"));
    }
    run.rounds_asked = run.rounds.len() + body.rounds;
    spawn_rounds(&ctx, ports, run, body.rounds).await;
    Ok(Json(json!({ "rounds": body.rounds })))
}

/// `POST /api/steering/runs/current/stop`: stop after the current step; at once between rounds.
pub async fn post_stop(State(ctx): State<AppCtx>) -> Result<Json<Value>, RouteError> {
    let _gate = ctx.steering.gate.lock().await;
    let (ports, run) = open_run(&ctx).await?;
    ctx.steering.stop.store(true, Ordering::SeqCst);
    if !ctx.steering.busy().await {
        let mut closed = steering_run::stopped(run, None);
        steering_run::save(&ports, &mut closed)
            .await
            .map_err(|e| failed("steering run save", e))?;
    }
    Ok(Json(json!({ "stopping": true })))
}

/// `POST /api/steering/runs/current/undo`: stop the run and delete its event, so the tariff in
/// force before it applies again. Works on a finished, stopped or interrupted run too.
pub async fn post_undo(State(ctx): State<AppCtx>) -> Result<Json<Value>, RouteError> {
    let _gate = ctx.steering.gate.lock().await;
    ctx.steering.stop.store(true, Ordering::SeqCst);
    if let Some(task) = ctx.steering.task.lock().await.take() {
        task.abort();
        let _ = task.await;
    }
    let (ports, run) = current(&ctx).await?;
    let Some(run) = run.filter(|r| r.state != RunState::Undone) else {
        return Err(refuse(StatusCode::CONFLICT, "there is no run to undo"));
    };
    let run = steering_run::undo(&ports, run).await.map_err(|e| {
        refuse(
            StatusCode::BAD_GATEWAY,
            &format!("the run could not be undone: {e}"),
        )
    })?;
    Ok(Json(json!(run)))
}

#[derive(Debug, Deserialize)]
pub struct ListQuery {
    pub limit: Option<i64>,
}

/// The most runs one list returns.
const MAX_LISTED_RUNS: i64 = 200;

/// `GET /api/steering/runs?limit=`: the kept runs, newest first, one line each (default 20).
pub async fn get_runs(
    State(ctx): State<AppCtx>,
    axum::extract::Query(q): axum::extract::Query<ListQuery>,
) -> Result<Json<Value>, RouteError> {
    let pool = store(&ctx).await?;
    let limit = q.limit.unwrap_or(20).clamp(1, MAX_LISTED_RUNS);
    let runs = runs::recent(&pool, limit)
        .await
        .map_err(|e| failed("steering run read", e))?;
    Ok(Json(json!(runs
        .iter()
        .map(crate::steering_run_log::run_summary)
        .collect::<Vec<_>>())))
}

/// `GET /api/steering/runs/{id}/csv`: one run as CSV (`steering_run_log::run_csv`).
pub async fn get_run_csv(
    State(ctx): State<AppCtx>,
    axum::extract::Path(id): axum::extract::Path<i64>,
) -> Result<impl axum::response::IntoResponse, RouteError> {
    let pool = store(&ctx).await?;
    let run = runs::by_id(&pool, id)
        .await
        .map_err(|e| failed("steering run read", e))?
        .ok_or_else(|| refuse(StatusCode::NOT_FOUND, &format!("no advisor run {id}")))?;
    Ok((
        [
            (
                axum::http::header::CONTENT_TYPE,
                "text/csv; charset=utf-8".to_string(),
            ),
            (
                axum::http::header::CONTENT_DISPOSITION,
                format!("attachment; filename=\"advisor-run-{id}.csv\""),
            ),
        ],
        crate::steering_run_log::run_csv(&run),
    ))
}

#[cfg(test)]
mod tests {
    use axum::http::{Method, StatusCode};
    use serde_json::json;

    use crate::test_support::send;
    use crate::AppCtx;

    #[tokio::test]
    async fn the_run_routes_need_the_store() {
        for (method, uri, body) in [
            (Method::GET, "/api/steering/runs/current", None),
            (
                Method::POST,
                "/api/steering/runs",
                Some(json!({"eventId": "ev-1", "thresholdKw": 2.0})),
            ),
            (Method::POST, "/api/steering/runs/current/accept", None),
            (Method::POST, "/api/steering/runs/current/stop", None),
            (Method::POST, "/api/steering/runs/current/undo", None),
        ] {
            let (status, _) = send(AppCtx::for_test(), method, uri, body).await;
            assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{uri}");
        }
    }

    #[tokio::test]
    async fn an_automatic_run_has_one_to_ten_rounds() {
        for rounds in [0, 11] {
            let (status, body) = send(
                AppCtx::for_test(),
                Method::POST,
                "/api/steering/runs/current/auto",
                Some(json!({ "rounds": rounds })),
            )
            .await;
            assert_eq!(status, StatusCode::BAD_REQUEST);
            assert!(body["error"].as_str().unwrap().contains("1 to 10"));
        }
    }
}
