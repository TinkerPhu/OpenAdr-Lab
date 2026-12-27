//! The steering target: the one fleet curve the operator wants, kept by the BFF (openspec
//! `fleet-steering-page` D3) so a reload, another device and a running advisor all read the same.
//!
//! One row, versioned. A save names the version it was edited from and is refused when another
//! save came first, so an edit from a stale page is never silently lost. Clearing saves an empty
//! curve rather than deleting the row, so the version never restarts and an old page cannot
//! recreate what was cleared.

use anyhow::Result;
use chrono::{DateTime, Duration, DurationRound, Utc};
use serde::Serialize;
use sqlx::PgPool;

use crate::fleet_plan::FleetPlan;
use crate::steering_gap::{planned_mean, TargetSlot};
use crate::steering_shape::{self, TargetShape};

/// The longest target, in slots: two days of hours, the longest plan horizon in the lab.
pub const MAX_SLOTS: usize = 48;

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SteeringTarget {
    /// 0 when nothing was ever saved.
    pub version: i64,
    pub updated_at: Option<DateTime<Utc>>,
    pub slots: Vec<TargetSlot>,
}

/// Why a target was refused before it reached the store.
pub fn validate(slots: &[TargetSlot]) -> Result<(), String> {
    if slots.len() > MAX_SLOTS {
        return Err(format!("a target has at most {MAX_SLOTS} slots"));
    }
    for (i, s) in slots.iter().enumerate() {
        if s.end <= s.start {
            return Err(format!("slot {} does not end after it starts", i + 1));
        }
        if !s.target_kw.is_finite() {
            return Err(format!("slot {} has no finite target", i + 1));
        }
        if let Some(prev) = i.checked_sub(1).map(|p| &slots[p]) {
            if s.start != prev.end {
                return Err(format!(
                    "slot {} does not start where slot {} ends",
                    i + 1,
                    i
                ));
            }
        }
    }
    Ok(())
}

/// The hours the cockpit steers: `hours` (at most [`MAX_SLOTS`]) back-to-back hours from the next
/// full hour after `now`. A new target and the cockpit's plan line both stand on this grid.
pub fn hour_grid(now: DateTime<Utc>, hours: usize) -> Vec<(DateTime<Utc>, DateTime<Utc>)> {
    let hour = Duration::hours(1);
    let first = now.duration_trunc(hour).unwrap_or(now) + hour;
    (0..hours.min(MAX_SLOTS) as i32)
        .map(|i| (first + hour * i, first + hour * (i + 1)))
        .collect()
}

/// A new target: `hours` hourly slots from the next full hour after `now`, each holding the plan's
/// mean over it shaped by `shape` (`steering_shape`), rounded to 0.1 kW, 0 where the plan has
/// nothing, so editing starts from what the fleet will do.
pub fn from_plan(
    plan: &FleetPlan,
    now: DateTime<Utc>,
    hours: usize,
    shape: TargetShape,
) -> Vec<TargetSlot> {
    let grid = hour_grid(now, hours);
    let planned: Vec<Option<f64>> = grid
        .iter()
        .map(|&(start, end)| planned_mean(plan, start, end).0)
        .collect();
    grid.into_iter()
        .zip(steering_shape::shape(&planned, shape))
        .map(|((start, end), kw)| TargetSlot {
            start,
            end,
            target_kw: kw.map_or(0.0, |kw| (kw * 10.0).round() / 10.0),
        })
        .collect()
}

pub async fn init_schema(pool: &PgPool) -> Result<()> {
    sqlx::query(
        "CREATE TABLE IF NOT EXISTS lab_recorder.steering_target (
            id INT PRIMARY KEY CHECK (id = 1),
            version BIGINT NOT NULL,
            updated_at TIMESTAMPTZ NOT NULL,
            slots_json JSONB NOT NULL
        )",
    )
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn load(pool: &PgPool) -> Result<SteeringTarget> {
    let row: Option<(i64, DateTime<Utc>, serde_json::Value)> = sqlx::query_as(
        "SELECT version, updated_at, slots_json FROM lab_recorder.steering_target WHERE id = 1",
    )
    .fetch_optional(pool)
    .await?;
    Ok(match row {
        Some((version, updated_at, slots)) => SteeringTarget {
            version,
            updated_at: Some(updated_at),
            slots: serde_json::from_value(slots)?,
        },
        None => SteeringTarget {
            version: 0,
            updated_at: None,
            slots: vec![],
        },
    })
}

/// Save `slots` over version `expected`. `Ok(None)` means another save came first.
pub async fn save(
    pool: &PgPool,
    expected: i64,
    slots: &[TargetSlot],
    now: DateTime<Utc>,
) -> Result<Option<SteeringTarget>> {
    let json = serde_json::to_value(slots)?;
    // The first save creates the row; every later one must name the version it was edited from.
    let sql = if expected == 0 {
        "INSERT INTO lab_recorder.steering_target (id, version, updated_at, slots_json)
         VALUES (1, 1, $1, $2)
         ON CONFLICT (id) DO NOTHING
         RETURNING version"
    } else {
        "UPDATE lab_recorder.steering_target
         SET version = version + 1, updated_at = $1, slots_json = $2
         WHERE id = 1 AND version = $3
         RETURNING version"
    };
    let query = sqlx::query_scalar(sql).bind(now).bind(&json);
    // Postgres refuses a parameter the statement does not use, so the version is bound only where
    // it is read.
    let query = if expected == 0 {
        query
    } else {
        query.bind(expected)
    };
    let version: Option<i64> = query.fetch_optional(pool).await?;
    Ok(version.map(|version| SteeringTarget {
        version,
        updated_at: Some(now),
        slots: slots.to_vec(),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fleet_plan::FleetPlanPoint;

    fn at(h: i64, m: i64) -> DateTime<Utc> {
        DateTime::from_timestamp(1_766_570_400 + h * 3600 + m * 60, 0).unwrap()
    }

    fn slot(h0: i64, h1: i64, kw: f64) -> TargetSlot {
        TargetSlot {
            start: at(h0, 0),
            end: at(h1, 0),
            target_kw: kw,
        }
    }

    #[test]
    fn validate_accepts_contiguous_finite_slots() {
        assert_eq!(validate(&[slot(0, 1, 5.0), slot(1, 2, -3.0)]), Ok(()));
        assert_eq!(validate(&[]), Ok(()));
    }

    #[test]
    fn validate_refuses_a_gap_a_reversed_slot_a_nan_and_too_many_slots() {
        assert!(validate(&[slot(0, 1, 5.0), slot(2, 3, 5.0)])
            .unwrap_err()
            .contains("does not start where"));
        assert!(validate(&[slot(1, 1, 5.0)])
            .unwrap_err()
            .contains("end after"));
        assert!(validate(&[slot(0, 1, f64::NAN)])
            .unwrap_err()
            .contains("finite"));
        let many: Vec<_> = (0..49).map(|h| slot(h, h + 1, 0.0)).collect();
        assert!(validate(&many).unwrap_err().contains("at most"));
    }

    #[test]
    fn hour_grid_is_hourly_from_the_next_full_hour_and_at_most_two_days() {
        let grid = hour_grid(at(0, 20), 100);
        assert_eq!(grid.len(), MAX_SLOTS);
        assert_eq!(grid[0], (at(1, 0), at(2, 0)));
        assert!(grid.windows(2).all(|w| w[0].1 == w[1].0));
    }

    #[test]
    fn from_plan_starts_at_the_next_full_hour_from_the_plan() {
        let plan = FleetPlan {
            at: at(0, 0),
            step_seconds: 3600,
            points: (0..4)
                .map(|h| FleetPlanPoint {
                    ts: at(h, 0),
                    net_import_kw: 10.0 * h as f64 + 0.04,
                    net_export_kw: 0.0,
                    contributing_vens: 2,
                })
                .collect(),
            plans: vec![],
            vens_without_plan: vec![],
        };
        let slots = from_plan(&plan, at(0, 20), 4, TargetShape::Plan);
        assert_eq!(slots[0].start, at(1, 0));
        assert_eq!(
            slots.iter().map(|s| s.target_kw).collect::<Vec<_>>(),
            vec![10.0, 20.0, 30.0, 0.0]
        );
        assert_eq!(validate(&slots), Ok(()));
    }
}
