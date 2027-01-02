//! The lowest peak import the fleet planned with a published pattern: the figure under each tile of
//! the Steering page's Published card.
//!
//! A pattern is the newest publish of its kind from its own `published_at` until the next one (or
//! now). During that time the VENs replan many times, and each replan changes the fleet's plan; the
//! tile shows the smallest of those plans' peak import, counted only for the fleet plans in which
//! every VEN it targeted had replanned on it (`replan_progress`, the one rule for that), so a plan
//! made before the tariff arrived is never credited to it. A plan's peak is read from the slot
//! holding its adoption instant onwards: what it still intends, not what lies behind it.
//!
//! Plans are immutable, so a closed pattern's figure never changes: it is stored on the published
//! entry with the instant it is complete up to (`steering_library::record_peak`), and the next
//! visit reads only the plans adopted after that instant. The open pattern's figure is caught up
//! in the background every few minutes (`spawn_catch_up`), one catch-up at a time, so a page visit
//! after a quiet night does not replay the night's plans while the page waits.

use std::collections::BTreeMap;

use anyhow::Result;
use chrono::{DateTime, Duration, Utc};
use sqlx::PgPool;

use crate::fleet_plan::{fleet_plan, latest_plans_at, plans_adopted_between, StoredPlan};
use crate::replan_progress::{replan_progress, seen_since, ReplanReference};
use crate::steering_library::{published, record_peak, Published, KINDS};

/// How often the background catch-up brings every published entry's figure up to date.
pub const CATCH_UP_EVERY: std::time::Duration = std::time::Duration::from_secs(5 * 60);

/// One catch-up at a time: a second caller waits, then reads what the first one stored instead
/// of replaying the same plans again.
static CATCH_UP: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// The lowest settled peak over the fleet plans of the window: `current` is each VEN's plan at the
/// window's start, `adopted` every plan adopted in it (in adoption order).
pub fn lowest_settled_peak_kw(
    current: Vec<StoredPlan>,
    adopted: &[StoredPlan],
    targets: &[String],
    known: &[String],
    reference: &ReplanReference,
) -> Option<f64> {
    let mut plans = current;
    let mut lowest: Option<f64> = None;
    for plan in adopted {
        let at = plan.created_at;
        match plans.iter_mut().find(|p| p.ven_name == plan.ven_name) {
            Some(slot) => *slot = plan.clone(),
            None => plans.push(plan.clone()),
        }
        let fleet = fleet_plan(&plans, known, at);
        if !replan_progress(targets, known, &fleet.plans, reference).settled {
            continue;
        }
        let step = Duration::seconds(fleet.step_seconds);
        let peak = fleet
            .points
            .iter()
            .filter(|p| p.ts + step > at)
            .map(|p| p.net_import_kw)
            .fold(None, |m: Option<f64>, kw| Some(m.map_or(kw, |m| m.max(kw))));
        if let Some(peak) = peak {
            lowest = Some(lowest.map_or(peak, |l: f64| l.min(peak)));
        }
    }
    lowest
}

/// When each entry stopped being the newest publish of its kind: the next entry's time, or `now`
/// for the newest. `entries` is newest first, as `steering_library::published` lists them.
pub fn windows(entries: &[Published], now: DateTime<Utc>) -> Vec<(DateTime<Utc>, DateTime<Utc>)> {
    entries
        .iter()
        .enumerate()
        .map(|(i, e)| {
            let end = if i == 0 {
                now
            } else {
                entries[i - 1].published_at
            };
            (e.published_at, end.max(e.published_at))
        })
        .collect()
}

/// Brings every entry's lowest peak up to date: reads the plans adopted since its `peak_through`
/// (or its publish) up to the end of its window, and stores the result.
pub async fn bring_up_to_date(
    pool: &PgPool,
    entries: &mut [Published],
    known: &[String],
    now: DateTime<Utc>,
) -> Result<()> {
    let spans = windows(entries, now);
    for (entry, (start, end)) in entries.iter_mut().zip(spans) {
        let from = entry.peak_through.unwrap_or(start).max(start);
        if from >= end {
            continue;
        }
        let targets: Vec<String> = serde_json::from_value(entry.vens.clone()).unwrap_or_default();
        let seen: BTreeMap<String, DateTime<Utc>> =
            seen_since(pool, &entry.event_id, start).await?;
        let current = latest_plans_at(pool, from).await?;
        let adopted = plans_adopted_between(pool, from, end).await?;
        let more = lowest_settled_peak_kw(
            current,
            &adopted,
            &targets,
            known,
            &ReplanReference::Seen(&seen),
        );
        let lowest = match (entry.lowest_peak_import_kw, more) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        };
        record_peak(pool, entry.id, lowest, end).await?;
        entry.lowest_peak_import_kw = lowest;
        entry.peak_through = Some(end);
    }
    Ok(())
}

/// The published entries of `kind`, newest first, each with its lowest peak brought up to date.
/// Serialised by `CATCH_UP`, and the list is read under it, so a caller that waited sees the
/// `peak_through` its predecessor stored.
pub async fn published_up_to_date(
    pool: &PgPool,
    kind: &str,
    known: &[String],
    now: DateTime<Utc>,
) -> Result<Vec<Published>> {
    let _one = CATCH_UP.lock().await;
    let mut entries = published(pool, kind).await?;
    bring_up_to_date(pool, &mut entries, known, now).await?;
    Ok(entries)
}

/// Keeps every kind's published figures current every `CATCH_UP_EVERY`, from the first pass at
/// start-up. Waits while the store is not connected; a failed pass is logged and retried next time.
pub fn spawn_catch_up(store: crate::fleet_store::SharedPool, fleet: crate::fleet::FleetState) {
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(CATCH_UP_EVERY);
        loop {
            tick.tick().await;
            let Some(pool) = store.read().await.clone() else {
                continue;
            };
            let known: Vec<String> = fleet.read().await.keys().cloned().collect();
            for kind in KINDS {
                if let Err(e) = published_up_to_date(&pool, kind, &known, Utc::now()).await {
                    tracing::warn!(kind, error = %e, "published peak catch-up failed");
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fleet_plan::PlanSlot;
    use serde_json::json;

    fn t(minute: i64) -> DateTime<Utc> {
        DateTime::from_timestamp(1_767_225_600 + minute * 60, 0).unwrap()
    }

    /// A plan of `ven` adopted at `minute`, planning `kw` import for the two hours from then.
    fn plan(ven: &str, minute: i64, kw: [f64; 2]) -> StoredPlan {
        let slots = (0..2)
            .map(|h| PlanSlot {
                start: t(minute + h * 60),
                end: t(minute + (h + 1) * 60),
                net_import_kw: kw[h as usize],
                ..PlanSlot::default()
            })
            .collect();
        StoredPlan {
            ven_name: ven.into(),
            plan_id: format!("{ven}-{minute}"),
            created_at: t(minute),
            slots,
            payload: json!({}),
        }
    }

    fn names(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn lowest_settled_peak_kw_counts_only_plans_after_every_target_replanned() {
        // Before the tariff both VENs plan 10 kW (fleet 20). ven-1 replans first to 4 kW: fleet 14,
        // but ven-2 has not replanned yet, so that plan is not the tariff's. Then ven-2 replans to
        // 5 kW (fleet 9), later ven-1 to 7 kW (fleet 12): the lowest settled peak is 9.
        let before = vec![
            plan("ven-1", -30, [10.0, 10.0]),
            plan("ven-2", -30, [10.0, 10.0]),
        ];
        let adopted = [
            plan("ven-1", 5, [4.0, 4.0]),
            plan("ven-2", 10, [5.0, 5.0]),
            plan("ven-1", 20, [7.0, 7.0]),
        ];
        let known = names(&["ven-1", "ven-2"]);
        let got =
            lowest_settled_peak_kw(before, &adopted, &[], &known, &ReplanReference::Since(t(0)));
        assert_eq!(got, Some(9.0));
    }

    #[test]
    fn lowest_settled_peak_kw_reads_a_plan_from_its_adoption_onward() {
        // Each replan still intends its first hour (30 kW); the old plan had ended by minute 0.
        let before = vec![plan("ven-1", -120, [50.0, 50.0])];
        let adopted = [
            plan("ven-1", 0, [30.0, 6.0]),
            plan("ven-1", 60, [30.0, 6.0]),
        ];
        let known = names(&["ven-1"]);
        let got = lowest_settled_peak_kw(
            before,
            &adopted,
            &[],
            &known,
            &ReplanReference::Since(t(-1)),
        );
        assert_eq!(got, Some(30.0));
        // Only the second plan is after the reference: its own first slot is 30 kW as well.
        let later = lowest_settled_peak_kw(
            vec![plan("ven-1", 0, [30.0, 6.0])],
            &[plan("ven-1", 120, [8.0, 6.0])],
            &[],
            &known,
            &ReplanReference::Since(t(60)),
        );
        assert_eq!(later, Some(8.0));
    }

    #[test]
    fn lowest_settled_peak_kw_is_none_while_a_target_has_not_replanned() {
        let before = vec![
            plan("ven-1", -30, [10.0, 10.0]),
            plan("ven-2", -30, [10.0, 10.0]),
        ];
        let adopted = [plan("ven-1", 5, [4.0, 4.0])];
        let known = names(&["ven-1", "ven-2"]);
        let got = lowest_settled_peak_kw(
            before,
            &adopted,
            &names(&["ven-1", "ven-2"]),
            &known,
            &ReplanReference::Since(t(0)),
        );
        assert_eq!(got, None);
        // Targeting only ven-1, its replan settles the tariff: 4 + ven-2's 10.
        let before = vec![
            plan("ven-1", -30, [10.0, 10.0]),
            plan("ven-2", -30, [10.0, 10.0]),
        ];
        let got = lowest_settled_peak_kw(
            before,
            &adopted,
            &names(&["ven-1"]),
            &known,
            &ReplanReference::Since(t(0)),
        );
        assert_eq!(got, Some(14.0));
    }
}
