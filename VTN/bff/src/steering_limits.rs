//! The limits lever: a fleet cap split into per-VEN import limits by room, or into one cap every
//! steered VEN shares, and the energy the limits ask for that the fleet's plans do not deliver.
//!
//! Pure: reads `steering_flexibility::HourFlexibility` and the target, returns numbers. Writing the
//! limits onto the VENs' events is `steering_event::rewrite_limits`; ordering the rounds,
//! `steering_run`.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::steering_flexibility::HourFlexibility;
use crate::steering_gap::TargetSlot;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct VenLimit {
    pub ven: String,
    pub limit_kw: f64,
}

/// The limits of one hour: what the fleet is held to, each VEN's share, and the excess no VEN had
/// room for.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct HourLimits {
    pub start: DateTime<Utc>,
    pub end: DateTime<Utc>,
    pub fleet_limit_kw: f64,
    pub limits: Vec<VenLimit>,
    pub shortfall_kw: f64,
}

impl HourLimits {
    pub fn limit_of(&self, ven: &str) -> Option<f64> {
        self.limits
            .iter()
            .find(|l| l.ven == ven)
            .map(|l| l.limit_kw)
    }
}

fn round_down(kw: f64) -> f64 {
    ((kw * 10.0 + 1e-9).floor() / 10.0).max(0.0)
}

/// How a round turns an hour's excess over the target into limits; the strategy picks one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SplitRule {
    /// One limit per VEN, the excess shared by each VEN's room (strategy `limits`).
    ByRoom,
    /// One cap every steered VEN shares (strategy `common_limits`).
    Common,
}

/// The limits for the next round. An hour whose steered plan is above its target by more than
/// `threshold_kw` gets new limits by `rule`; every other hour keeps the limits it has (`current`).
/// Limits only tighten within a run: a VEN's new limit is never above its current one.
pub fn split(
    hours: &[HourFlexibility],
    target: &[TargetSlot],
    current: &[HourLimits],
    threshold_kw: f64,
    rule: SplitRule,
) -> Vec<HourLimits> {
    target
        .iter()
        .filter_map(|slot| {
            let held = current.iter().find(|h| h.start == slot.start);
            let Some(hour) = hours.iter().find(|h| h.start == slot.start) else {
                return held.cloned();
            };
            let planned: f64 = hour.vens.iter().filter_map(|v| v.planned_kw).sum();
            let excess = planned - slot.target_kw;
            if excess <= threshold_kw {
                return held.cloned();
            }
            let (limits, shortfall_kw) = match rule {
                SplitRule::ByRoom => share_by_room(hour, excess, held),
                SplitRule::Common => share_common(hour, planned - excess, held),
            };
            Some(HourLimits {
                start: slot.start,
                end: slot.end,
                fleet_limit_kw: slot.target_kw,
                limits,
                shortfall_kw,
            })
        })
        .collect()
}

/// Limits summing to the target: the excess shared in proportion to each VEN's room, no VEN below
/// its floor, rounded down to 0.1 kW; what exceeds the fleet's room is the shortfall.
fn share_by_room(
    hour: &HourFlexibility,
    excess: f64,
    held: Option<&HourLimits>,
) -> (Vec<VenLimit>, f64) {
    let room: f64 = hour.vens.iter().map(|v| v.room_kw()).sum();
    let limits = hour
        .vens
        .iter()
        .filter_map(|v| {
            let planned = v.planned_kw?;
            let floor = v.floor_kw()?;
            let share = if room > 0.0 {
                excess * v.room_kw() / room
            } else {
                0.0
            };
            let mut limit_kw = round_down((planned - share).max(floor));
            if let Some(was) = held.and_then(|h| h.limit_of(&v.ven)) {
                limit_kw = limit_kw.min(was);
            }
            Some(VenLimit {
                ven: v.ven.clone(),
                limit_kw,
            })
        })
        .collect();
    (limits, (excess - room).max(0.0))
}

/// What the VENs of `hour` would import together under one cap of `cap_kw`: each its plan, held to
/// the cap, never below what it can reach.
fn import_under_cap(hour: &HourFlexibility, cap_kw: f64) -> f64 {
    hour.vens
        .iter()
        .filter_map(|v| Some(v.planned_kw?.min(cap_kw.max(v.floor_kw()?))))
        .sum()
}

/// One cap for every VEN: the highest (0.1 kW steps) under which their imports sum to at most
/// `goal_kw` (the target), never below the lowest floor among them. Every VEN's entry carries the
/// same cap, so `unserved_kwh` and the page read it as they read a split by room. What the cap
/// cannot bring down (a VEN that cannot go below it) is the shortfall.
fn share_common(
    hour: &HourFlexibility,
    goal_kw: f64,
    held: Option<&HourLimits>,
) -> (Vec<VenLimit>, f64) {
    let floors = hour.vens.iter().filter_map(|v| v.floor_kw());
    let lowest = floors.fold(f64::INFINITY, f64::min);
    if !lowest.is_finite() {
        return (vec![], (import_under_cap(hour, 0.0) - goal_kw).max(0.0));
    }
    let highest = hour
        .vens
        .iter()
        .filter_map(|v| v.planned_kw)
        .fold(lowest, f64::max);
    // The import under a cap rises with the cap: bisect for the highest cap that meets the goal.
    let (mut lo, mut hi) = (lowest, highest);
    for _ in 0..40 {
        let mid = (lo + hi) / 2.0;
        if import_under_cap(hour, mid) <= goal_kw {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    let mut cap_kw = round_down(lo).max(round_down(lowest));
    if let Some(was) = held.and_then(|h| h.limits.first()).map(|l| l.limit_kw) {
        cap_kw = cap_kw.min(was);
    }
    let limits = hour
        .vens
        .iter()
        .map(|v| VenLimit {
            ven: v.ven.clone(),
            limit_kw: cap_kw,
        })
        .collect();
    (limits, (import_under_cap(hour, cap_kw) - goal_kw).max(0.0))
}

/// The planned import above each VEN's limit, summed over the limited hours and VENs (kWh): what
/// the limits ask for that the plans the VENs adopted do not deliver.
pub fn unserved_kwh(hours: &[HourFlexibility], limits: &[HourLimits]) -> f64 {
    limits
        .iter()
        .filter_map(|l| Some((l, hours.iter().find(|h| h.start == l.start)?)))
        .map(|(l, h)| {
            let hours_long = (l.end - l.start).num_seconds() as f64 / 3600.0;
            l.limits
                .iter()
                .filter_map(|vl| {
                    let planned = h.vens.iter().find(|v| v.ven == vl.ven)?.planned_kw?;
                    Some((planned - vl.limit_kw).max(0.0) * hours_long)
                })
                .sum::<f64>()
        })
        .sum()
}

#[cfg(test)]
#[path = "steering_limits_tests.rs"]
mod tests;
