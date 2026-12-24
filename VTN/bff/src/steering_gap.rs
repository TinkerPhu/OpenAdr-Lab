//! The gap between the fleet plan and the steering target, hour by hour (openspec
//! `fleet-steering-page` D3): the one place the page and the advisor read it from.
//!
//! The plan is the summed fleet plan (`fleet_plan::fleet_plan`) over the VENs being steered; the
//! target is the operator's curve. Both are net power, kW, positive = import. A target slot counts
//! only when every steered VEN has a plan covering all of it: a sum over fewer VENs is a different
//! quantity, so such an hour is marked and left out of the mean, never compared as if complete.

use anyhow::Result;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::PgPool;

use crate::fleet_plan::FleetPlan;

/// One interval of the target curve.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TargetSlot {
    pub start: DateTime<Utc>,
    pub end: DateTime<Utc>,
    /// Wanted net fleet power, kW, positive = import.
    pub target_kw: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct GapRow {
    pub start: DateTime<Utc>,
    pub end: DateTime<Utc>,
    pub target_kw: f64,
    /// The plan's mean net power over the slot, from the points that fall in it; `None` if none do.
    pub planned_kw: Option<f64>,
    /// `planned_kw - target_kw`: positive means the fleet plans more import than wanted.
    pub gap_kw: Option<f64>,
    /// The fewest VENs any plan point in the slot was summed over.
    pub contributing_vens: usize,
    /// Every steered VEN planned the whole slot.
    pub complete: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Gap {
    pub rows: Vec<GapRow>,
    /// Mean of |gap| over the complete rows; `None` when no row is complete.
    pub mean_abs_gap_kw: Option<f64>,
    pub complete_rows: usize,
    /// How many VENs are being steered: what "complete" is measured against.
    pub steered_vens: usize,
}

/// The plan's mean net power over `[start, end)`, the fewest VENs behind it, and whether the
/// plan's points cover the whole interval.
pub fn planned_mean(
    plan: &FleetPlan,
    start: DateTime<Utc>,
    end: DateTime<Utc>,
) -> (Option<f64>, usize, bool) {
    let inside: Vec<_> = plan
        .points
        .iter()
        .filter(|p| p.ts >= start && p.ts < end)
        .collect();
    if inside.is_empty() {
        return (None, 0, false);
    }
    let mean = inside
        .iter()
        .map(|p| p.net_import_kw - p.net_export_kw)
        .sum::<f64>()
        / inside.len() as f64;
    let fewest = inside
        .iter()
        .map(|p| p.contributing_vens)
        .min()
        .unwrap_or(0);
    let covered = inside.len() as i64 * plan.step_seconds >= (end - start).num_seconds();
    (Some(mean), fewest, covered)
}

/// The gap of `plan` (summed over the steered VENs) against `target`.
pub fn gap(plan: &FleetPlan, target: &[TargetSlot], steered_vens: usize) -> Gap {
    let rows: Vec<GapRow> = target
        .iter()
        .map(|slot| {
            let (planned_kw, contributing_vens, covered) = planned_mean(plan, slot.start, slot.end);
            GapRow {
                start: slot.start,
                end: slot.end,
                target_kw: slot.target_kw,
                planned_kw,
                gap_kw: planned_kw.map(|p| p - slot.target_kw),
                contributing_vens,
                complete: covered && steered_vens > 0 && contributing_vens == steered_vens,
            }
        })
        .collect();
    let complete: Vec<f64> = rows
        .iter()
        .filter(|r| r.complete)
        .filter_map(|r| r.gap_kw)
        .collect();
    Gap {
        mean_abs_gap_kw: (!complete.is_empty())
            .then(|| complete.iter().map(|g| g.abs()).sum::<f64>() / complete.len() as f64),
        complete_rows: complete.len(),
        rows,
        steered_vens,
    }
}

/// The fleet plan as of `at`, summed over the steered VENs only (`vens` empty: every known VEN),
/// and how many VENs that is. The page's gap, a new target and every advisor round read this.
pub async fn steered_plan(
    pool: &PgPool,
    known: &[String],
    vens: &[String],
    at: DateTime<Utc>,
) -> Result<(FleetPlan, usize)> {
    let steered: Vec<String> = if vens.is_empty() {
        known.to_vec()
    } else {
        vens.to_vec()
    };
    let plans: Vec<_> = crate::fleet_plan::latest_plans_at(pool, at)
        .await?
        .into_iter()
        .filter(|p| steered.contains(&p.ven_name))
        .collect();
    Ok((
        crate::fleet_plan::fleet_plan(&plans, &steered, at),
        steered.len(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fleet_plan::FleetPlanPoint;

    fn t(hour_quarter: i64) -> DateTime<Utc> {
        DateTime::from_timestamp(1_766_570_400 + hour_quarter * 900, 0).unwrap()
    }

    /// A plan on a 15-minute grid: `(import, export, vens)` per point from quarter 0.
    fn plan(points: &[(f64, f64, usize)]) -> FleetPlan {
        FleetPlan {
            at: t(0),
            step_seconds: 900,
            points: points
                .iter()
                .enumerate()
                .map(|(i, &(imp, exp, n))| FleetPlanPoint {
                    ts: t(i as i64),
                    net_import_kw: imp,
                    net_export_kw: exp,
                    contributing_vens: n,
                })
                .collect(),
            plans: vec![],
            vens_without_plan: vec![],
        }
    }

    fn slot(from_q: i64, to_q: i64, target_kw: f64) -> TargetSlot {
        TargetSlot {
            start: t(from_q),
            end: t(to_q),
            target_kw,
        }
    }

    #[test]
    fn gap_is_the_hourly_planned_mean_minus_the_target() {
        let p = plan(&[
            (50.0, 0.0, 3),
            (54.0, 0.0, 3),
            (52.0, 0.0, 3),
            (52.0, 0.0, 3),
        ]);
        let g = gap(&p, &[slot(0, 4, 45.0)], 3);
        assert_eq!(g.rows[0].planned_kw, Some(52.0));
        assert_eq!(g.rows[0].gap_kw, Some(7.0));
        assert!(g.rows[0].complete);
        assert_eq!(g.mean_abs_gap_kw, Some(7.0));
    }

    #[test]
    fn gap_nets_export_against_import() {
        let p = plan(&[(2.0, 12.0, 1); 4]);
        let g = gap(&p, &[slot(0, 4, -5.0)], 1);
        assert_eq!(g.rows[0].planned_kw, Some(-10.0));
        assert_eq!(g.rows[0].gap_kw, Some(-5.0));
    }

    #[test]
    fn gap_flags_an_hour_some_vens_do_not_plan_and_leaves_it_out_of_the_mean() {
        let p = plan(&[
            (10.0, 0.0, 3),
            (10.0, 0.0, 3),
            (10.0, 0.0, 3),
            (10.0, 0.0, 3),
            (8.0, 0.0, 2),
            (8.0, 0.0, 2),
            (8.0, 0.0, 2),
            (8.0, 0.0, 2),
        ]);
        let g = gap(&p, &[slot(0, 4, 12.0), slot(4, 8, 0.0)], 3);
        assert!(g.rows[0].complete);
        assert!(!g.rows[1].complete);
        assert_eq!(g.rows[1].contributing_vens, 2);
        assert_eq!(g.complete_rows, 1);
        assert_eq!(g.mean_abs_gap_kw, Some(2.0));
    }

    #[test]
    fn gap_flags_an_hour_the_plan_covers_only_in_part() {
        let p = plan(&[(10.0, 0.0, 1), (10.0, 0.0, 1)]);
        let g = gap(&p, &[slot(0, 4, 10.0)], 1);
        assert!(!g.rows[0].complete);
        assert_eq!(g.mean_abs_gap_kw, None);
    }

    #[test]
    fn gap_beyond_the_plan_has_no_planned_value() {
        let p = plan(&[(10.0, 0.0, 1); 4]);
        let g = gap(&p, &[slot(8, 12, 10.0)], 1);
        assert_eq!(g.rows[0].planned_kw, None);
        assert_eq!(g.rows[0].gap_kw, None);
        assert!(!g.rows[0].complete);
    }
}
