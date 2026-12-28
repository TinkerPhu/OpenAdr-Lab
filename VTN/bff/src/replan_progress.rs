//! How far the targeted VENs are through replanning on a change: the one rule the fleet plan
//! comparison and the steering advisor both read (openspec `fleet-steering-page` D8).
//!
//! A VEN counts as replanned once the plan it is working to was adopted after its reference
//! instant:
//! - for a published or updated **event**, the instant the VEN said it saw that version
//!   (`OpenAdrArrived` in `fleet_trace`, traced once per new id or new `modificationDateTime`).
//!   A routine replan that happened before the VEN polled the event does not count, because
//!   that plan cannot have priced it;
//! - for a change with no event (an objective switch), the change instant itself.
//!
//! It never decides whether the replan *did* anything; that is the plan comparison's reading.

use std::collections::{BTreeMap, BTreeSet};

use anyhow::Result;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::PgPool;

use crate::fleet_plan::ContributingPlan;

/// What each VEN's plan must postdate.
pub enum ReplanReference<'a> {
    /// Every VEN: the change instant.
    Since(DateTime<Utc>),
    /// Per VEN: when it saw the event. A VEN missing here has not seen it yet.
    Seen(&'a BTreeMap<String, DateTime<Utc>>),
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ReplanProgress {
    pub replanned: usize,
    pub total: usize,
    /// Every targeted VEN has replanned (and there is at least one).
    pub settled: bool,
    /// The targeted VENs still to replan, by name.
    pub pending: Vec<String>,
    pub label: String,
}

/// The progress over `targets` (empty: every known VEN, the OpenADR reading of no targets).
///
/// `plans` is the plan each VEN works to now; `known` every VEN the fleet feed knows. A targeted
/// VEN with no plan counts as not yet replanned.
pub fn replan_progress(
    targets: &[String],
    known: &[String],
    plans: &[ContributingPlan],
    reference: &ReplanReference,
) -> ReplanProgress {
    let targeted: BTreeSet<&str> = if targets.is_empty() {
        known
            .iter()
            .map(String::as_str)
            .chain(plans.iter().map(|p| p.ven_name.as_str()))
            .collect()
    } else {
        targets.iter().map(String::as_str).collect()
    };
    let created: BTreeMap<&str, DateTime<Utc>> = plans
        .iter()
        .map(|p| (p.ven_name.as_str(), p.created_at))
        .collect();
    let is_replanned = |ven: &str| {
        let reference_at = match reference {
            ReplanReference::Since(at) => Some(*at),
            ReplanReference::Seen(seen) => seen.get(ven).copied(),
        };
        matches!((created.get(ven), reference_at), (Some(c), Some(r)) if *c > r)
    };
    let pending: Vec<String> = targeted
        .iter()
        .filter(|v| !is_replanned(v))
        .map(|v| v.to_string())
        .collect();
    let total = targeted.len();
    let replanned = total - pending.len();
    ReplanProgress {
        replanned,
        total,
        settled: total > 0 && pending.is_empty(),
        pending,
        label: format!("{replanned} of {total} VENs replanned"),
    }
}

/// One changed event: the VEN it is for (`None`: every VEN) and when each VEN saw it.
pub type EventSeen<'a> = (Option<&'a str>, BTreeMap<String, DateTime<Utc>>);

/// When each VEN had seen every event a round changed for it (`fleet-cockpit-limits` D5): per event
/// the VENs it is for (`None`: every VEN) and when each saw it. A VEN counts from the latest of its
/// events, and not at all while one of them is unseen.
pub fn seen_all(per_event: &[EventSeen]) -> BTreeMap<String, DateTime<Utc>> {
    let vens: BTreeSet<&String> = per_event.iter().flat_map(|(_, seen)| seen.keys()).collect();
    vens.into_iter()
        .filter_map(|ven| {
            per_event
                .iter()
                .filter(|(only, _)| only.is_none_or(|o| o == ven))
                .map(|(_, seen)| seen.get(ven).copied())
                .collect::<Option<Vec<_>>>()?
                .into_iter()
                .max()
                .map(|at| (ven.clone(), at))
        })
        .collect()
}

/// When each VEN first saw `event_id` at or after `since`: the version current since then, as the
/// VEN traces a version only when it is new to it.
pub async fn seen_since(
    pool: &PgPool,
    event_id: &str,
    since: DateTime<Utc>,
) -> Result<BTreeMap<String, DateTime<Utc>>> {
    let rows: Vec<(String, DateTime<Utc>)> = sqlx::query_as(
        "SELECT ven_name, min(ts) FROM lab_recorder.fleet_trace
         WHERE event_id = $1 AND kind = 'OpenAdrArrived' AND ts >= $2
         GROUP BY ven_name",
    )
    .bind(event_id)
    .bind(since)
    .fetch_all(pool)
    .await?;
    Ok(rows.into_iter().collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(minute: i64) -> DateTime<Utc> {
        DateTime::from_timestamp(1_760_000_000 + minute * 60, 0).unwrap()
    }

    fn plan(ven: &str, created_minute: i64) -> ContributingPlan {
        ContributingPlan {
            ven_name: ven.into(),
            plan_id: format!("{ven}-{created_minute}"),
            created_at: t(created_minute),
        }
    }

    #[test]
    fn seen_all_counts_a_ven_from_the_latest_of_its_events_once_it_saw_them_all() {
        let price = BTreeMap::from([("ven-1".to_string(), t(2)), ("ven-2".to_string(), t(3))]);
        let limit_1 = BTreeMap::from([("ven-1".to_string(), t(4))]);
        let limit_2 = BTreeMap::new();
        let seen = seen_all(&[
            (None, price),
            (Some("ven-1"), limit_1),
            (Some("ven-2"), limit_2),
        ]);
        assert_eq!(seen, BTreeMap::from([("ven-1".to_string(), t(4))]));
    }

    fn names(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn replan_progress_without_event_uses_plan_time() {
        let plans = [plan("ven-1", 1), plan("ven-2", 1), plan("ven-3", -1)];
        let p = replan_progress(&[], &[], &plans, &ReplanReference::Since(t(0)));
        assert_eq!((p.replanned, p.total, p.settled), (2, 3, false));
        assert_eq!(p.pending, names(&["ven-3"]));
        assert_eq!(p.label, "2 of 3 VENs replanned");
    }

    #[test]
    fn replan_progress_is_settled_when_every_targeted_ven_has() {
        let plans = [plan("ven-1", 1), plan("ven-2", 1), plan("ven-3", -1)];
        let p = replan_progress(
            &names(&["ven-1", "ven-2"]),
            &[],
            &plans,
            &ReplanReference::Since(t(0)),
        );
        assert_eq!((p.replanned, p.total, p.settled), (2, 2, true));
    }

    #[test]
    fn replan_progress_counts_a_known_ven_without_a_plan_as_pending() {
        let plans = [plan("ven-1", 1)];
        let p = replan_progress(
            &[],
            &names(&["ven-9"]),
            &plans,
            &ReplanReference::Since(t(0)),
        );
        assert_eq!((p.replanned, p.total), (1, 2));
        assert_eq!(p.pending, names(&["ven-9"]));
    }

    #[test]
    fn replan_progress_counts_a_ven_after_it_saw_the_event() {
        let seen = BTreeMap::from([("ven-1".to_string(), t(2)), ("ven-2".to_string(), t(2))]);
        let plans = [plan("ven-1", 3), plan("ven-2", 3)];
        let p = replan_progress(&[], &[], &plans, &ReplanReference::Seen(&seen));
        assert_eq!((p.replanned, p.settled), (2, true));
    }

    /// The publish was at minute 0; ven-1 replanned on its own at minute 1 and only polled the
    /// event at minute 2. Its plan cannot have priced the event, so it is still pending.
    #[test]
    fn replan_progress_ignores_a_periodic_replan_before_the_poll() {
        let seen = BTreeMap::from([("ven-1".to_string(), t(2))]);
        let plans = [plan("ven-1", 1)];
        let p = replan_progress(&[], &[], &plans, &ReplanReference::Seen(&seen));
        assert_eq!((p.replanned, p.total), (0, 1));
    }

    #[test]
    fn replan_progress_counts_a_ven_that_has_not_seen_the_event_as_pending() {
        let seen = BTreeMap::new();
        let plans = [plan("ven-1", 5)];
        let p = replan_progress(&[], &[], &plans, &ReplanReference::Seen(&seen));
        assert_eq!(p.pending, names(&["ven-1"]));
    }

    #[test]
    fn replan_progress_with_no_ven_is_never_settled() {
        let p = replan_progress(&[], &[], &[], &ReplanReference::Since(t(0)));
        assert_eq!((p.total, p.settled), (0, false));
    }
}
