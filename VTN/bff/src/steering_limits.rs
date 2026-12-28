//! The limits lever: a fleet cap split into per-VEN import limits by room, and the energy the
//! limits ask for that the fleet's plans do not deliver (openspec `fleet-cockpit-limits` D3).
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

/// The limits for the next round. An hour whose steered plan is above its target by more than
/// `threshold_kw` gets limits summing to the target: the excess shared in proportion to each VEN's
/// room, no VEN below its floor, rounded down to 0.1 kW; what exceeds the fleet's room is the
/// hour's shortfall. Limits only tighten: an hour keeps the limits it has (`current`) where the plan
/// is no longer above, and a VEN's new limit is never above its current one.
pub fn split(
    hours: &[HourFlexibility],
    target: &[TargetSlot],
    current: &[HourLimits],
    threshold_kw: f64,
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
            Some(HourLimits {
                start: slot.start,
                end: slot.end,
                fleet_limit_kw: slot.target_kw,
                limits,
                shortfall_kw: (excess - room).max(0.0),
            })
        })
        .collect()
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
