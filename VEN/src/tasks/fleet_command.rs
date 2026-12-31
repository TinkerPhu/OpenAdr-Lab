//! Carrying out the fleet's commands (openspec `opportunistic-objective` D10).
//!
//! Reads each message the fleet publisher received on `command/objective` and hands it to
//! `services::objective::decide_fleet_command` and `set_objective` (the setter the VEN UI uses too).
//! Owns only the memory of the last command applied, which tells a broker redelivery from a new
//! command. Never decides what a payload means itself and never writes the objective setting
//! directly.

use chrono::{DateTime, Utc};
use tracing::{info, warn};

use crate::app_ctx::{ActiveObjective, PlanTriggerTx, Telemetry};
use crate::controller::telemetry_port::FleetCommandMessage;
use crate::entities::objective_setting::ObjectiveSource;
use crate::services::objective::{decide_fleet_command, set_objective, FleetCommandDecision};

/// What the commands act on.
#[derive(Clone)]
pub struct FleetCommandTargets {
    pub setting: ActiveObjective,
    pub trigger: PlanTriggerTx,
    pub telemetry: Telemetry,
}

/// Carry out commands until the publisher's channel closes.
pub fn spawn(
    mut commands: tokio::sync::mpsc::Receiver<FleetCommandMessage>,
    targets: FleetCommandTargets,
) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let mut last_objective: Option<DateTime<Utc>> = None;
        while let Some(message) = commands.recv().await {
            objective(&message.payload, &mut last_objective, &targets).await;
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

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use lab_core::fleet_channel::leaf;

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
        }
    }

    fn objective_message(payload: &[u8]) -> FleetCommandMessage {
        FleetCommandMessage {
            leaf: leaf::COMMAND_OBJECTIVE,
            payload: payload.to_vec(),
        }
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
