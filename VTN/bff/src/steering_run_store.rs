//! Where advisor runs are kept, and the real ports a run works through (openspec
//! `fleet-steering-page` D9).
//!
//! A run is one row: its state in a column (so a restart can find the ones that were waiting) and
//! the whole run, rounds included, as JSON. The ports are the BFF's own parts: the business
//! credential for the event, the fleet store for plans and traces, the live fleet for the VEN
//! list. Nothing here decides anything about a round.

use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use anyhow::Result;
use chrono::{DateTime, Utc};
use lab_core::wire_contract::PayloadReader;
use serde_json::Value;
use sqlx::PgPool;

use crate::replan_progress::{
    replan_progress, seen_all, seen_since, ReplanProgress, ReplanReference,
};
use crate::steering_flexibility::HourFlexibility;
use crate::steering_gap::{gap, steered_plan, Gap, TargetSlot};
use crate::steering_run::{ChangedEvent, Run, RunState, SteeringPorts};
use crate::AppCtx;

/// The one advisor task the BFF runs at a time, and how to stop it.
#[derive(Default)]
pub struct SteeringRuntime {
    /// Serialises the routes that change a run, so two clicks cannot start two tasks.
    pub gate: tokio::sync::Mutex<()>,
    pub stop: Arc<AtomicBool>,
    pub task: tokio::sync::Mutex<Option<tokio::task::JoinHandle<()>>>,
}

impl SteeringRuntime {
    /// A round task is still running.
    pub async fn busy(&self) -> bool {
        self.task
            .lock()
            .await
            .as_ref()
            .is_some_and(|t| !t.is_finished())
    }
}

/// Every table the steering page keeps (target, plan accuracy, runs), and the restart rule: a run
/// that was waiting for replans lost its task with the previous process.
pub async fn init_steering_schema(pool: &PgPool) -> Result<()> {
    crate::steering_target::init_schema(pool).await?;
    crate::plan_accuracy::init_schema(pool).await?;
    init_schema(pool).await?;
    let interrupted = mark_interrupted(pool).await?;
    if interrupted > 0 {
        tracing::info!(
            runs = interrupted,
            "steering runs marked interrupted after a restart"
        );
    }
    Ok(())
}

async fn init_schema(pool: &PgPool) -> Result<()> {
    sqlx::query(
        "CREATE TABLE IF NOT EXISTS lab_recorder.steering_run (
            id BIGSERIAL PRIMARY KEY,
            created_at TIMESTAMPTZ NOT NULL,
            state TEXT NOT NULL,
            payload_json JSONB NOT NULL
        )",
    )
    .execute(pool)
    .await?;
    Ok(())
}

fn state_name(state: RunState) -> String {
    serde_json::to_value(state)
        .ok()
        .and_then(|v| v.as_str().map(str::to_string))
        .unwrap_or_default()
}

/// Store `run`; the first save assigns its id.
pub async fn save(pool: &PgPool, run: &Run) -> Result<i64> {
    let state = state_name(run.state);
    if run.id == 0 {
        let id: i64 = sqlx::query_scalar(
            "INSERT INTO lab_recorder.steering_run (created_at, state, payload_json)
             VALUES ($1, $2, '{}'::jsonb) RETURNING id",
        )
        .bind(run.created_at)
        .bind(&state)
        .fetch_one(pool)
        .await?;
        let stored = Run { id, ..run.clone() };
        sqlx::query("UPDATE lab_recorder.steering_run SET payload_json = $2 WHERE id = $1")
            .bind(id)
            .bind(serde_json::to_value(&stored)?)
            .execute(pool)
            .await?;
        return Ok(id);
    }
    sqlx::query("UPDATE lab_recorder.steering_run SET state = $2, payload_json = $3 WHERE id = $1")
        .bind(run.id)
        .bind(&state)
        .bind(serde_json::to_value(run)?)
        .execute(pool)
        .await?;
    Ok(run.id)
}

/// The newest run, if there was one.
pub async fn latest(pool: &PgPool) -> Result<Option<Run>> {
    Ok(recent(pool, 1).await?.into_iter().next())
}

/// The newest `limit` runs, newest first.
pub async fn recent(pool: &PgPool, limit: i64) -> Result<Vec<Run>> {
    let rows: Vec<Value> = sqlx::query_scalar(
        "SELECT payload_json FROM lab_recorder.steering_run ORDER BY id DESC LIMIT $1",
    )
    .bind(limit)
    .fetch_all(pool)
    .await?;
    Ok(rows
        .into_iter()
        .map(serde_json::from_value)
        .collect::<Result<_, _>>()?)
}

/// One run by its id.
pub async fn by_id(pool: &PgPool, id: i64) -> Result<Option<Run>> {
    let row: Option<Value> =
        sqlx::query_scalar("SELECT payload_json FROM lab_recorder.steering_run WHERE id = $1")
            .bind(id)
            .fetch_optional(pool)
            .await?;
    Ok(row.map(serde_json::from_value).transpose()?)
}

/// At start-up: a run that was waiting for replans lost its task with the old process. It is
/// marked interrupted rather than resumed silently; its event stays on the VTN for Undo.
pub async fn mark_interrupted(pool: &PgPool) -> Result<u64> {
    let interrupted = state_name(RunState::Interrupted);
    Ok(sqlx::query(
        "UPDATE lab_recorder.steering_run
         SET state = $1,
             payload_json = jsonb_set(jsonb_set(payload_json, '{state}', to_jsonb($1::text)),
                                      '{note}', to_jsonb('the BFF restarted while this round waited'::text))
         WHERE state = $2",
    )
    .bind(&interrupted)
    .bind(state_name(RunState::Waiting))
    .execute(pool)
    .await?
    .rows_affected())
}

/// The ports of a run in the BFF.
pub struct BffPorts {
    pub ctx: AppCtx,
    pub pool: PgPool,
}

/// `steering_flexibility::hours` over the fleet's stored plans and the flexibility each VEN keeps
/// on the live state; `vens` empty is every known VEN. The cockpit route and the run both read it.
/// The known VENs, and the flexibility each last published (the one read of the fleet's live
/// flexibility; `fleet::VenLiveState::flexibility`).
pub async fn fleet_flexibility(
    ctx: &AppCtx,
) -> (
    Vec<String>,
    std::collections::BTreeMap<String, crate::steering_flexibility::Flexibility>,
) {
    let fleet = ctx.fleet.read().await;
    let flex = fleet
        .iter()
        .filter_map(|(v, s)| Some((v.clone(), s.flexibility.clone()?)))
        .collect();
    (fleet.keys().cloned().collect(), flex)
}

pub async fn steering_flexibility(
    ctx: &AppCtx,
    pool: &PgPool,
    vens: &[String],
    grid: &[(DateTime<Utc>, DateTime<Utc>)],
) -> Result<Vec<HourFlexibility>> {
    let now = Utc::now();
    let (known, flex) = fleet_flexibility(ctx).await;
    let vens = if vens.is_empty() {
        known
    } else {
        vens.to_vec()
    };
    let plans = crate::fleet_plan::latest_plans_at(pool, now).await?;
    Ok(crate::steering_flexibility::hours(
        &plans, &flex, &vens, grid, now,
    ))
}

impl BffPorts {
    async fn known(&self) -> Vec<String> {
        self.ctx.fleet.read().await.keys().cloned().collect()
    }
}

impl SteeringPorts for BffPorts {
    fn now(&self) -> DateTime<Utc> {
        Utc::now()
    }
    async fn sleep(&self, d: std::time::Duration) {
        tokio::time::sleep(d).await
    }
    async fn read_event(&self, id: &str) -> Result<Value> {
        self.ctx
            .business
            .get_json(&format!("/events/{id}"), None)
            .await
    }
    async fn put_event(&self, id: &str, body: Value) -> Result<()> {
        self.ctx
            .business
            .put_json(&format!("/events/{id}"), body, None)
            .await?;
        crate::routes::events::invalidate_events_cache(&self.ctx).await;
        Ok(())
    }
    async fn delete_event(&self, id: &str) -> Result<()> {
        self.ctx
            .business
            .delete_json(&format!("/events/{id}"), None)
            .await?;
        crate::routes::events::invalidate_events_cache(&self.ctx).await;
        Ok(())
    }
    async fn reader(&self) -> PayloadReader {
        crate::fleet_signals::payload_reader(&self.ctx.business).await
    }
    async fn gap(&self, vens: &[String], target: &[TargetSlot]) -> Result<Gap> {
        let (plan, steered) =
            steered_plan(&self.pool, &self.known().await, vens, Utc::now()).await?;
        Ok(gap(&plan, target, steered))
    }
    async fn replan(
        &self,
        vens: &[String],
        since: DateTime<Utc>,
        events: &[ChangedEvent],
    ) -> Result<ReplanProgress> {
        let known = self.known().await;
        let (plan, _) = steered_plan(&self.pool, &known, vens, Utc::now()).await?;
        let mut per_event = Vec::with_capacity(events.len());
        for e in events {
            let seen = seen_since(&self.pool, &e.event_id, since).await?;
            per_event.push((e.ven.as_deref(), seen));
        }
        let seen = seen_all(&per_event);
        Ok(replan_progress(
            vens,
            &known,
            &plan.plans,
            &ReplanReference::Seen(&seen),
        ))
    }
    async fn save(&self, run: &Run) -> Result<i64> {
        save(&self.pool, run).await
    }
    async fn flexibility(
        &self,
        vens: &[String],
        target: &[TargetSlot],
    ) -> Result<Vec<HourFlexibility>> {
        let grid: Vec<_> = target.iter().map(|s| (s.start, s.end)).collect();
        steering_flexibility(&self.ctx, &self.pool, vens, &grid).await
    }
    async fn pin(&self, vens: &[String], until: Option<DateTime<Utc>>) -> Result<()> {
        let publisher = self
            .ctx
            .fleet_commands
            .clone()
            .ok_or_else(|| anyhow::anyhow!("no fleet broker is configured"))?;
        let vens = if vens.is_empty() {
            self.known().await
        } else {
            vens.to_vec()
        };
        crate::fleet_command::pin_vens(
            publisher.as_ref(),
            &self.ctx.fleet_root,
            &vens,
            until,
            Utc::now(),
        )
        .map_err(|e| anyhow::anyhow!("forecast pin not published: {e}"))
    }
}
