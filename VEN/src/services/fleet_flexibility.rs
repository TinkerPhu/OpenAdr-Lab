//! When a VEN republishes its flexibility on the fleet channel (openspec `fleet-cockpit-limits` D1).
//!
//! Decides only "is a publish due": on a new plan, or once the last publish is
//! `FLEXIBILITY_REPUBLISH_MIN` old. Reads nothing; the bridge task `tasks::fleet_flexibility` reads
//! the clock and the state and passes them in. Never computes a flexibility of its own.

use chrono::{DateTime, Duration, Utc};
use lab_core::fleet_channel::FLEXIBILITY_REPUBLISH_MIN;
use uuid::Uuid;

/// The last publish: the plan it was simulated along and when it went out.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LastFlexibility {
    pub plan_id: Uuid,
    pub at: DateTime<Utc>,
}

pub fn flexibility_due(last: Option<LastFlexibility>, plan_id: Uuid, now: DateTime<Utc>) -> bool {
    match last {
        None => true,
        Some(l) => {
            l.plan_id != plan_id || now - l.at >= Duration::minutes(FLEXIBILITY_REPUBLISH_MIN)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn at(min: u32) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 12, 28, 12, min, 0).unwrap()
    }

    #[test]
    fn flexibility_due_on_the_first_publish_and_on_a_new_plan() {
        let a = Uuid::new_v4();
        assert!(flexibility_due(None, a, at(0)));
        let last = LastFlexibility {
            plan_id: a,
            at: at(0),
        };
        assert!(!flexibility_due(Some(last), a, at(1)));
        assert!(flexibility_due(Some(last), Uuid::new_v4(), at(1)));
    }

    #[test]
    fn flexibility_due_again_after_the_republish_interval_on_the_same_plan() {
        let a = Uuid::new_v4();
        let last = LastFlexibility {
            plan_id: a,
            at: at(0),
        };
        assert!(!flexibility_due(Some(last), a, at(4)));
        assert!(flexibility_due(Some(last), a, at(5)));
    }
}
