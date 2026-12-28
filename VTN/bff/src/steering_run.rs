//! An advisor run: rounds of suggest → publish → wait for the replans → measure (openspec
//! `fleet-steering-page` D9).
//!
//! The run is a state machine over ports, so a test drives a whole run in virtual time against
//! fakes: the VTN event (read, rewrite in place, delete), the store, the replan count
//! (`replan_progress`), the gap (`steering_gap`), the clock and the sleep. Every step is saved
//! before the next begins, so the page shows the run as it stands and a restart finds it.
//!
//! What a round changes is decided by `steering_advice`; how the event is written, by
//! `steering_event`. This module only orders the steps and records them. A frozen run pins the
//! steered VENs' forecast inputs before its first measurement and releases them on every save of
//! the run once it is closed (openspec `fleet-cockpit-freeze`), so no end can forget them.

use std::future::Future;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use anyhow::{anyhow, Result};
use chrono::{DateTime, Duration, Utc};
use lab_core::wire_contract::PayloadReader;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::replan_progress::ReplanProgress;
use crate::steering_advice::{
    stop_reason, suggest, update_gain, AdvisorSettings, StopReason, SuggestedHour,
};
use crate::steering_event::{hour_prices, rewrite_values};
use crate::steering_gap::{Gap, TargetSlot};

/// How often a waiting round asks whether every VEN has replanned.
pub const POLL: std::time::Duration = std::time::Duration::from_secs(10);
/// How long a round waits for the replans before it measures what it has.
pub const REPLAN_TIMEOUT: Duration = Duration::minutes(5);
/// A VEN's clock may run a little behind the BFF's: a "seen" this much before the update counts.
const SEEN_SLACK: Duration = Duration::seconds(10);
/// The most rounds one automatic run may ask for.
pub const MAX_AUTO_ROUNDS: usize = 10;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum RunState {
    /// A suggestion is waiting to be accepted.
    Suggesting,
    /// A round was published; its replans are awaited.
    Waiting,
    /// The run stopped by itself (`stop_reason` says why).
    Done,
    /// The operator stopped it.
    Stopped,
    /// The operator undid it: its event is deleted.
    Undone,
    /// The BFF restarted while it waited; its event is still on the VTN.
    Interrupted,
}

impl RunState {
    /// A run in this state still owns the steering: no second run may start.
    pub fn is_open(self) -> bool {
        matches!(self, Self::Suggesting | Self::Waiting)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Round {
    pub n: usize,
    pub published_at: DateTime<Utc>,
    /// The hours this round changed, from and to.
    pub changes: Vec<SuggestedHour>,
    pub replan: Option<ReplanProgress>,
    /// Measured before every targeted VEN had replanned.
    pub partial: bool,
    pub measured_at: Option<DateTime<Utc>>,
    pub gap: Option<Gap>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Run {
    /// 0 until the store assigns one.
    pub id: i64,
    pub created_at: DateTime<Utc>,
    pub event_id: String,
    /// The steered VENs; empty is every VEN.
    pub vens: Vec<String>,
    /// The target as it was when the run started: the run steers to this, not a later edit.
    pub target: Vec<TargetSlot>,
    pub settings: AdvisorSettings,
    pub threshold_kw: f64,
    /// Rounds an automatic run may still reach (0: one accepted suggestion at a time).
    pub rounds_asked: usize,
    pub state: RunState,
    pub stop_reason: Option<StopReason>,
    pub note: Option<String>,
    /// The gap before the first round.
    pub baseline: Gap,
    /// The start of each of the event's hours, in its order; `gains` follows it.
    pub hours: Vec<DateTime<Utc>>,
    /// Each event hour's current gain (`steering_advice::update_gain`).
    pub gains: Vec<f64>,
    /// The suggestion awaiting acceptance (empty once the run is closed).
    pub suggestion: Vec<SuggestedHour>,
    pub rounds: Vec<Round>,
    /// The steered VENs' forecast inputs are pinned while the run is open.
    #[serde(default)]
    pub frozen: bool,
}

impl Run {
    /// The mean gap before the run, then after each measured round.
    pub fn means(&self) -> Vec<Option<f64>> {
        std::iter::once(self.baseline.mean_abs_gap_kw)
            .chain(
                self.rounds
                    .iter()
                    .filter_map(|r| r.gap.as_ref().map(|g| g.mean_abs_gap_kw)),
            )
            .collect()
    }
}

/// What the run reaches outside itself. Production: `steering_run_store::BffPorts`.
pub trait SteeringPorts: Send + Sync + 'static {
    fn now(&self) -> DateTime<Utc>;
    fn sleep(&self, d: std::time::Duration) -> impl Future<Output = ()> + Send;
    fn read_event(&self, id: &str) -> impl Future<Output = Result<Value>> + Send;
    fn put_event(&self, id: &str, body: Value) -> impl Future<Output = Result<()>> + Send;
    fn delete_event(&self, id: &str) -> impl Future<Output = Result<()>> + Send;
    fn reader(&self) -> impl Future<Output = PayloadReader> + Send;
    fn gap(
        &self,
        vens: &[String],
        target: &[TargetSlot],
    ) -> impl Future<Output = Result<Gap>> + Send;
    fn replan(
        &self,
        vens: &[String],
        since: DateTime<Utc>,
        event_id: &str,
    ) -> impl Future<Output = Result<ReplanProgress>> + Send;
    /// Store the run; returns its id (assigned on the first save).
    fn save(&self, run: &Run) -> impl Future<Output = Result<i64>> + Send;
    /// Pin the forecast inputs of `vens` (empty: every VEN) until `until`; `None` releases them.
    fn pin(
        &self,
        vens: &[String],
        until: Option<DateTime<Utc>>,
    ) -> impl Future<Output = Result<()>> + Send;
}

/// What the page asks for to start a run.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StartRequest {
    /// The advisor's event, just published by the page.
    pub event_id: String,
    #[serde(default)]
    pub vens: Vec<String>,
    pub threshold_kw: f64,
    #[serde(default)]
    pub settings: AdvisorSettings,
    /// Pin the steered VENs' forecast inputs for the run.
    #[serde(default)]
    pub freeze: bool,
}

async fn suggestion_for<P: SteeringPorts>(
    ports: &P,
    run: &Run,
    gap: &Gap,
) -> Result<Vec<SuggestedHour>> {
    let event = ports.read_event(&run.event_id).await?;
    let prices = hour_prices(&event, &ports.reader().await).map_err(|e| anyhow!(e))?;
    Ok(suggest(&prices, gap, &run.gains, &run.settings))
}

/// Store the run; a closed frozen run also releases its VENs' pins (again on a later save: a
/// release is idempotent, and the one that failed is retried).
pub async fn save<P: SteeringPorts>(ports: &P, run: &mut Run) -> Result<()> {
    run.id = ports.save(run).await?;
    if run.frozen && !run.state.is_open() {
        if let Err(e) = ports.pin(&run.vens, None).await {
            tracing::warn!(run = run.id, error = %e, "forecast pins not released");
        }
    }
    Ok(())
}

/// Start a run on the event the page published: measure the gap, make the first suggestion.
pub async fn start<P: SteeringPorts>(
    ports: &P,
    req: StartRequest,
    target: Vec<TargetSlot>,
) -> Result<Run> {
    if req.freeze {
        let until = ports.now() + Duration::hours(lab_core::fleet_channel::MAX_FORECAST_PIN_H);
        ports.pin(&req.vens, Some(until)).await?;
    }
    let gap = ports.gap(&req.vens, &target).await?;
    let mut run = Run {
        id: 0,
        created_at: ports.now(),
        event_id: req.event_id,
        vens: req.vens,
        target,
        settings: req.settings,
        threshold_kw: req.threshold_kw,
        rounds_asked: 0,
        state: RunState::Suggesting,
        stop_reason: None,
        note: None,
        baseline: gap.clone(),
        hours: vec![],
        gains: vec![],
        suggestion: vec![],
        rounds: vec![],
        frozen: req.freeze,
    };
    let suggestion = suggestion_for(ports, &run, &gap).await?;
    run.hours = suggestion.iter().map(|s| s.start).collect();
    run.gains = suggestion.iter().map(|s| s.gain).collect();
    run.suggestion = suggestion;
    if let Some(reason) = stop_reason(&run.means(), run.threshold_kw, 0, 0) {
        close(&mut run, RunState::Done, Some(reason));
    }
    save(ports, &mut run).await?;
    Ok(run)
}

fn close(run: &mut Run, state: RunState, reason: Option<StopReason>) {
    run.state = state;
    run.stop_reason = reason;
    run.suggestion.clear();
}

/// Publish the pending suggestion, wait for the replans, measure, and suggest again, up to `n`
/// times or until a stop rule or `stop` ends the run. Returns the run as it was left.
pub async fn run_rounds<P: SteeringPorts>(
    ports: &P,
    mut run: Run,
    n: usize,
    stop: Arc<AtomicBool>,
) -> Result<Run> {
    for _ in 0..n {
        if stop.load(Ordering::SeqCst) {
            close(&mut run, RunState::Stopped, None);
            break;
        }
        // Publish: the event as the VTN holds it, with this round's prices.
        let event = ports.read_event(&run.event_id).await?;
        let body = rewrite_values(&event, &run.suggestion).map_err(|e| anyhow!(e))?;
        ports.put_event(&run.event_id, body).await?;
        let published_at = ports.now();
        run.rounds.push(Round {
            n: run.rounds.len() + 1,
            published_at,
            changes: std::mem::take(&mut run.suggestion)
                .into_iter()
                .filter(|c| c.changed())
                .collect(),
            replan: None,
            partial: false,
            measured_at: None,
            gap: None,
        });
        run.state = RunState::Waiting;
        save(ports, &mut run).await?;

        // Wait until every steered VEN works to a plan made after it saw this version.
        let (progress, partial) = loop {
            let progress = ports
                .replan(&run.vens, published_at - SEEN_SLACK, &run.event_id)
                .await?;
            if progress.settled {
                break (progress, false);
            }
            if ports.now() - published_at >= REPLAN_TIMEOUT {
                break (progress, true);
            }
            if stop.load(Ordering::SeqCst) {
                close(&mut run, RunState::Stopped, None);
                save(ports, &mut run).await?;
                return Ok(run);
            }
            ports.sleep(POLL).await;
        };

        // Measure, and learn how each hour answered its change.
        let gap = ports.gap(&run.vens, &run.target).await?;
        let before = run
            .rounds
            .iter()
            .rev()
            .skip(1)
            .find_map(|r| r.gap.clone())
            .unwrap_or_else(|| run.baseline.clone());
        let round = run.rounds.last_mut().expect("pushed above");
        for change in &round.changes {
            let planned = |g: &Gap| {
                g.rows
                    .iter()
                    .find(|r| r.start == change.start)
                    .and_then(|r| r.planned_kw)
            };
            let (Some(was), Some(now)) = (planned(&before), planned(&gap)) else {
                continue;
            };
            if let Some(i) = run.hours.iter().position(|h| *h == change.start) {
                run.gains[i] = update_gain(
                    run.gains[i],
                    change.to.import_eur_per_kwh - change.from.import_eur_per_kwh,
                    now - was,
                    &run.settings,
                );
            }
        }
        round.replan = Some(progress);
        round.partial = partial;
        round.measured_at = Some(ports.now());
        round.gap = Some(gap.clone());

        let done = run.rounds.len();
        if let Some(reason) = stop_reason(&run.means(), run.threshold_kw, done, run.rounds_asked) {
            close(&mut run, RunState::Done, Some(reason));
            save(ports, &mut run).await?;
            return Ok(run);
        }
        run.suggestion = suggestion_for(ports, &run, &gap).await?;
        run.state = RunState::Suggesting;
        save(ports, &mut run).await?;
    }
    Ok(run)
}

/// The run closed by the operator, or by a failure (`note` says which), between rounds.
pub fn stopped(mut run: Run, note: Option<String>) -> Run {
    let reason = run.stop_reason;
    close(&mut run, RunState::Stopped, reason);
    run.note = note.or(run.note);
    run
}

/// Undo a run: its event is deleted, so the tariff that was in force before applies again.
pub async fn undo<P: SteeringPorts>(ports: &P, mut run: Run) -> Result<Run> {
    ports.delete_event(&run.event_id).await?;
    let reason = run.stop_reason;
    close(&mut run, RunState::Undone, reason);
    save(ports, &mut run).await?;
    Ok(run)
}

#[cfg(test)]
#[path = "steering_run_tests.rs"]
mod tests;
