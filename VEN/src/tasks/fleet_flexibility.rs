//! Publishing the site's flexibility to the fleet channel (openspec `fleet-cockpit-limits` D1, the
//! `flexibility` leaf).
//!
//! A bridge like `fleet_plan`: it reads the headroom trajectory the sim tick already derives along
//! the active plan (`AppState::site_headroom_forecast`) and publishes it when
//! `services::fleet_flexibility::flexibility_due` says so. It checks every `CHECK`, so a new plan's
//! trajectory (computed on the tick after the adoption) goes out within that. It computes nothing,
//! never touches the plan, and is not started for a VEN that does not publish.

use std::sync::Arc;

use chrono::Utc;

use crate::controller::telemetry_port::{FlexibilityBody, TelemetryPort};
use crate::services::fleet_flexibility::{flexibility_due, LastFlexibility};
use crate::state::AppState;

const CHECK: std::time::Duration = std::time::Duration::from_secs(30);

pub fn spawn(
    state: AppState,
    telemetry: Arc<dyn TelemetryPort>,
    ven_name: String,
) -> Option<tokio::task::JoinHandle<()>> {
    if !telemetry.publishes() {
        return None;
    }
    Some(tokio::spawn(async move {
        let mut last: Option<LastFlexibility> = None;
        let mut tick = tokio::time::interval(CHECK);
        loop {
            tick.tick().await;
            last = publish_if_due(&state, telemetry.as_ref(), &ven_name, last, Utc::now()).await;
        }
    }))
}

/// One check: publish when due; returns the publish now on record.
async fn publish_if_due(
    state: &AppState,
    telemetry: &dyn TelemetryPort,
    ven_name: &str,
    last: Option<LastFlexibility>,
    now: chrono::DateTime<Utc>,
) -> Option<LastFlexibility> {
    let Some(plan) = state.active_plan().await else {
        return last;
    };
    let slots = state.site_headroom_forecast().await;
    if slots.is_empty() || !flexibility_due(last, plan.id, now) {
        return last;
    }
    telemetry
        .publish_flexibility(FlexibilityBody {
            ven_name,
            published_at: now,
            plan_id: plan.id,
            slots: &slots,
        })
        .await;
    Some(LastFlexibility {
        plan_id: plan.id,
        at: now,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::controller::telemetry_port::{to_wire, TelemetryBody};
    use crate::entities::plan::SiteHeadroomForecastSlot;
    use crate::services::test_support::plans::flat_plan;
    use async_trait::async_trait;
    use chrono::Duration;
    use std::sync::Mutex;

    #[derive(Default)]
    struct Recorder {
        bodies: Mutex<Vec<serde_json::Value>>,
    }

    #[async_trait]
    impl TelemetryPort for Recorder {
        async fn publish_telemetry(&self, _body: TelemetryBody<'_>) {}
        async fn publish_flexibility(&self, body: FlexibilityBody<'_>) {
            let wire = serde_json::from_str(&to_wire(&body).unwrap()).unwrap();
            self.bodies.lock().unwrap().push(wire);
        }
        fn is_connected(&self) -> bool {
            true
        }
    }

    #[tokio::test]
    async fn publish_if_due_sends_the_trajectory_of_a_new_plan_once_until_it_is_due_again() {
        let state = AppState::new();
        let port = Recorder::default();
        let now = Utc::now();
        assert_eq!(
            publish_if_due(&state, &port, "ven-7", None, now).await,
            None
        );

        let plan = flat_plan(300, 4, now);
        let id = plan.id;
        state.set_active_plan(Some(plan)).await;
        state
            .set_site_headroom_forecast(vec![SiteHeadroomForecastSlot {
                ts: now,
                up_kw: -2.5,
                down_kw: 11.0,
            }])
            .await;
        let last = publish_if_due(&state, &port, "ven-7", None, now).await;
        let again = publish_if_due(&state, &port, "ven-7", last, now + Duration::minutes(1)).await;
        assert_eq!(again, last);

        let bodies = port.bodies.lock().unwrap();
        assert_eq!(bodies.len(), 1);
        assert_eq!(bodies[0]["venName"], "ven-7");
        assert_eq!(bodies[0]["plan_id"], serde_json::json!(id));
        assert_eq!(bodies[0]["slots"][0]["up_kw"], -2.5);
        assert_eq!(bodies[0]["slots"][0]["down_kw"], 11.0);
    }
}
