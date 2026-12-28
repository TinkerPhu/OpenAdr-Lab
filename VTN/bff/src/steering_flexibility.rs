//! How far each steered VEN could move in each steering hour (openspec `fleet-cockpit-limits` D2).
//!
//! Reads two things the VENs publish and computes nothing of its own about them: the plan (`plan`
//! leaf, stored) and the flexibility along it (`flexibility` leaf, the VEN's headroom trajectory,
//! kept in `fleet::VenLiveState`). Per hour it averages what is there with the cockpit's own rule
//! (`steering_gap::planned_mean` for the plan; the same mean over the slots for the reach).

use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::fleet_plan::{fleet_plan, StoredPlan};
use crate::steering_gap::planned_mean;

/// One slot of a VEN's flexibility message, with the VEN's field names (`dto`): `up_kw` is the net
/// power under a sustained export commitment, so the lowest it can reach; `down_kw` the highest.
/// Signed, import positive.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct FlexibilitySlot {
    pub ts: DateTime<Utc>,
    pub up_kw: f64,
    pub down_kw: f64,
}

/// A VEN's `flexibility` leaf as it published it.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Flexibility {
    pub published_at: DateTime<Utc>,
    pub plan_id: String,
    pub slots: Vec<FlexibilitySlot>,
}

/// One VEN in one hour: its plan and how far it could go either way (kW, means over the hour).
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct VenHour {
    pub ven: String,
    pub planned_kw: Option<f64>,
    pub lowest_kw: Option<f64>,
    pub highest_kw: Option<f64>,
}

impl VenHour {
    /// How far an import limit could bring the VEN down: planned import above what it can reach,
    /// never below zero import (an import limit cannot ask for export). 0 when either is unknown.
    pub fn room_kw(&self) -> f64 {
        match (self.planned_kw, self.lowest_kw) {
            (Some(p), Some(l)) => (p - l.max(0.0)).max(0.0),
            _ => 0.0,
        }
    }

    /// The lowest import limit the VEN could keep: what it can reach, never below 0.
    pub fn floor_kw(&self) -> Option<f64> {
        self.lowest_kw.map(|l| l.max(0.0))
    }
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct HourFlexibility {
    pub start: DateTime<Utc>,
    pub end: DateTime<Utc>,
    pub vens: Vec<VenHour>,
}

/// The mean lowest and highest reachable power over the slots starting in `[start, end)`.
pub fn reach(
    flex: &Flexibility,
    start: DateTime<Utc>,
    end: DateTime<Utc>,
) -> (Option<f64>, Option<f64>) {
    let inside: Vec<_> = flex
        .slots
        .iter()
        .filter(|s| s.ts >= start && s.ts < end)
        .collect();
    if inside.is_empty() {
        return (None, None);
    }
    let n = inside.len() as f64;
    (
        Some(inside.iter().map(|s| s.up_kw).sum::<f64>() / n),
        Some(inside.iter().map(|s| s.down_kw).sum::<f64>() / n),
    )
}

/// Every steered VEN in every hour of `grid`: from its latest plan in `plans` (as of `at`) and its
/// flexibility in `flex`; what a VEN has not published is `None`.
pub fn hours(
    plans: &[StoredPlan],
    flex: &BTreeMap<String, Flexibility>,
    vens: &[String],
    grid: &[(DateTime<Utc>, DateTime<Utc>)],
    at: DateTime<Utc>,
) -> Vec<HourFlexibility> {
    let per_ven: Vec<_> = vens
        .iter()
        .map(|ven| {
            let own: Vec<StoredPlan> = plans
                .iter()
                .filter(|p| &p.ven_name == ven)
                .cloned()
                .collect();
            (
                ven,
                fleet_plan(&own, std::slice::from_ref(ven), at),
                flex.get(ven),
            )
        })
        .collect();
    grid.iter()
        .map(|&(start, end)| HourFlexibility {
            start,
            end,
            vens: per_ven
                .iter()
                .map(|(ven, plan, flex)| {
                    let (lowest_kw, highest_kw) =
                        flex.map_or((None, None), |f| reach(f, start, end));
                    VenHour {
                        ven: (*ven).clone(),
                        planned_kw: planned_mean(plan, start, end).0,
                        lowest_kw,
                        highest_kw,
                    }
                })
                .collect(),
        })
        .collect()
}

#[cfg(test)]
#[path = "steering_flexibility_tests.rs"]
mod tests;
