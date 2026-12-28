//! Carrying out the fleet's commands (openspec `opportunistic-objective` D10, `fleet-cockpit-freeze`).
//!
//! Reads each message the fleet publisher received on a command leaf and dispatches it by leaf:
//! `command/objective` to `services::objective::decide_fleet_command` and `set_objective` (the setter
//! the VEN UI uses too), `command/forecast_pin` to `services::forecast_pin`. Owns only the memory of the
//! last command applied per leaf, which tells a broker redelivery from a new command, and the timer
//! that ends a pin at its `until`. Never decides what a payload means itself and never writes the
//! objective setting or the pin directly.

use std::sync::Arc;

use chrono::{DateTime, Utc};
use lab_core::fleet_channel::leaf;
use tracing::{info, warn};

use crate::app_ctx::{ActiveObjective, PlanTriggerTx, Telemetry};
use crate::controller::telemetry_port::FleetCommandMessage;
use crate::controller::WeatherForecastPort;
use crate::entities::objective_setting::ObjectiveSource;
use crate::services::forecast_pin::{
    decide_forecast_pin, pin_forecasts, release_forecasts, ForecastPinDecision,
};
use crate::services::objective::{decide_fleet_command, set_objective, FleetCommandDecision};
use crate::state::AppState;

/// What the commands act on.
#[derive(Clone)]
pub struct FleetCommandTargets {
    pub setting: ActiveObjective,
    pub trigger: PlanTriggerTx,
    pub telemetry: Telemetry,
    pub state: AppState,
    /// The weather port before the pin decorator: what a new pin holds.
    pub live_weather: Arc<dyn WeatherForecastPort>,
    /// When this VEN started: a pin set before it is not re-applied.
    pub started_at: DateTime<Utc>,
}

/// Carry out commands until the publisher's channel closes.
pub fn spawn(
    mut commands: tokio::sync::mpsc::Receiver<FleetCommandMessage>,
    targets: FleetCommandTargets,
) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let mut last_objective: Option<DateTime<Utc>> = None;
        let mut last_pin: Option<DateTime<Utc>> = None;
        while let Some(message) = commands.recv().await {
            match message.leaf {
                leaf::COMMAND_FORECAST_PIN => {
                    forecast_pin(&message.payload, &mut last_pin, &targets).await
                }
                _ => objective(&message.payload, &mut last_objective, &targets).await,
            }
        }
    })
}

async fn objective(
    payload: &[u8],
    last_applied: &mut Option<DateTime<Utc>>,
    t: &FleetCommandTargets,
) {
    let current = t.setting.read().await.clone();
    let target = match decide_fleet_command(payload, *last_applied, &current) {
        FleetCommandDecision::Apply(cmd) => {
            *last_applied = Some(cmd.requested_at);
            info!(objective = ?cmd.objective, requested_at = %cmd.requested_at, "fleet command: objective set");
            Some((cmd.objective, ObjectiveSource::Fleet))
        }
        FleetCommandDecision::RevertToProfile => {
            info!(objective = ?current.profile_objective, "fleet command withdrawn: back to the profile objective");
            Some((current.profile_objective, ObjectiveSource::Profile))
        }
        FleetCommandDecision::Ignore(why) => {
            info!(why, "fleet command ignored");
            None
        }
        FleetCommandDecision::Malformed(error) => {
            warn!(error, "fleet command unreadable; objective unchanged");
            None
        }
    };
    if let Some((objective, source)) = target {
        set_objective(
            &t.setting,
            &t.trigger,
            t.telemetry.as_ref(),
            objective,
            source,
            Utc::now(),
        )
        .await;
    }
}

async fn forecast_pin(
    payload: &[u8],
    last_applied: &mut Option<DateTime<Utc>>,
    t: &FleetCommandTargets,
) {
    let now = Utc::now();
    match decide_forecast_pin(payload, *last_applied, t.started_at, now) {
        ForecastPinDecision::Pin(cmd) => {
            *last_applied = Some(cmd.requested_at);
            pin_forecasts(
                &t.state,
                t.live_weather.as_ref(),
                t.telemetry.as_ref(),
                &cmd,
                now,
            )
            .await;
            info!(until = %cmd.until, "fleet command: forecast inputs pinned");
            let (state, telemetry) = (t.state.clone(), t.telemetry.clone());
            let wait = (cmd.until - now).to_std().unwrap_or_default();
            tokio::spawn(async move {
                tokio::time::sleep(wait).await;
                release_forecasts(&state, telemetry.as_ref(), Some(cmd.requested_at)).await;
            });
        }
        ForecastPinDecision::Release => {
            release_forecasts(&t.state, t.telemetry.as_ref(), None).await;
            info!("fleet command: forecast pin released");
        }
        ForecastPinDecision::Ignore(why) => info!(why, "forecast pin command ignored"),
        ForecastPinDecision::Refused(why) => warn!(why, "forecast pin command refused"),
        ForecastPinDecision::Malformed(error) => warn!(error, "forecast pin command unreadable"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entities::asset::{PlanTrigger, PlanTriggerSignal};
    use crate::entities::objective_setting::ObjectiveSetting;
    use crate::entities::planner_params::PlannerObjective;

    fn targets(
        setting: ActiveObjective,
        trigger: PlanTriggerTx,
        telemetry: Telemetry,
    ) -> FleetCommandTargets {
        FleetCommandTargets {
            setting,
            trigger,
            telemetry,
            state: AppState::new(),
            live_weather: Arc::new(crate::controller::NoopWeatherPort),
            started_at: Utc::now() - chrono::Duration::hours(1),
        }
    }

    fn objective_message(payload: &[u8]) -> FleetCommandMessage {
        FleetCommandMessage {
            leaf: leaf::COMMAND_OBJECTIVE,
            payload: payload.to_vec(),
        }
    }

    /// A pin command pins the forecast inputs, its withdrawal releases them.
    #[tokio::test]
    async fn a_pin_command_pins_and_its_withdrawal_releases() {
        let setting: ActiveObjective = Arc::new(tokio::sync::RwLock::new(
            ObjectiveSetting::from_profile(PlannerObjective::MinCost),
        ));
        let (tx, _rx) = tokio::sync::watch::channel(PlanTriggerSignal::bare(PlanTrigger::Periodic));
        let t = targets(
            setting,
            Arc::new(tx),
            Arc::new(crate::controller::telemetry_port::NoTelemetry),
        );
        let state = t.state.clone();
        let (cmd_tx, cmd_rx) = tokio::sync::mpsc::channel(8);
        let task = spawn(cmd_rx, t);
        let now = Utc::now();
        let pin = serde_json::to_vec(&lab_core::fleet_channel::ForecastPinCommand {
            until: now + chrono::Duration::hours(1),
            requested_at: now,
        })
        .unwrap();
        let message = |payload: Vec<u8>| FleetCommandMessage {
            leaf: leaf::COMMAND_FORECAST_PIN,
            payload,
        };
        cmd_tx.send(message(pin)).await.unwrap();
        while !state.forecast_pin_state().await.pinned {
            tokio::task::yield_now().await;
        }
        cmd_tx.send(message(Vec::new())).await.unwrap();
        drop(cmd_tx);
        task.await.unwrap();
        assert!(!state.forecast_pin_state().await.pinned);
    }

    /// End to end through the channel: a command applies with the fleet as its source, its
    /// redelivery is ignored after a local change, and the withdrawal of a command no longer in
    /// force leaves that change alone.
    #[tokio::test]
    async fn commands_apply_once_and_never_undo_a_later_local_change() {
        let setting: ActiveObjective = Arc::new(tokio::sync::RwLock::new(
            ObjectiveSetting::from_profile(PlannerObjective::MinCost),
        ));
        let (tx, _rx) = tokio::sync::watch::channel(PlanTriggerSignal::bare(PlanTrigger::Periodic));
        let trigger: PlanTriggerTx = Arc::new(tx);
        let telemetry: Telemetry = Arc::new(crate::controller::telemetry_port::NoTelemetry);
        let (cmd_tx, cmd_rx) = tokio::sync::mpsc::channel(8);
        let task = spawn(
            cmd_rx,
            targets(setting.clone(), trigger.clone(), telemetry.clone()),
        );

        let command = br#"{"objective": "opportunistic", "requested_at": "2026-10-16T12:00:00Z"}"#;
        cmd_tx.send(objective_message(command)).await.unwrap();
        cmd_tx.send(objective_message(b"")).await.unwrap(); // withdrawn while in force
        cmd_tx.send(objective_message(command)).await.unwrap(); // redelivery
        drop(cmd_tx);
        task.await.unwrap();
        let s = setting.read().await.clone();
        assert_eq!(
            (s.objective, s.source),
            (PlannerObjective::MinCost, ObjectiveSource::Profile),
            "applied, withdrawn back to the profile, redelivery ignored"
        );

        // A local change after the fleet's command survives the command's redelivery.
        let (cmd_tx, cmd_rx) = tokio::sync::mpsc::channel(8);
        let task = spawn(cmd_rx, targets(setting.clone(), trigger, telemetry.clone()));
        cmd_tx.send(objective_message(command)).await.unwrap();
        // Let the consumer apply it before the local change.
        while setting.read().await.source != ObjectiveSource::Fleet {
            tokio::task::yield_now().await;
        }
        setting
            .write()
            .await
            .set(PlannerObjective::MinGhg, ObjectiveSource::VenUi, Utc::now());
        cmd_tx.send(objective_message(command)).await.unwrap();
        cmd_tx.send(objective_message(b"")).await.unwrap();
        drop(cmd_tx);
        task.await.unwrap();
        let s = setting.read().await.clone();
        assert_eq!(
            (s.objective, s.source),
            (PlannerObjective::MinGhg, ObjectiveSource::VenUi)
        );
    }
}
