//! What one published signal did to the plans, per VEN and asset, and how much freedom it took from
//! the VENs (operator decisions 2026-12-28, UC 16 in docs/use-cases/SYSTEM-USE-CASES.md).
//!
//! "Before" is the plan each VEN had stored just before the signal, "after" the plan it works to
//! now (`fleet_plan::latest_plans_at`, the same reading as the fleet plan comparison). An hour is
//! compared only where both plans cover it whole, so a longer horizon is not counted as an effect.
//! Pure: reads stored plans, the event's intervals and the VENs' flexibility; decides nothing.

use std::collections::{BTreeMap, BTreeSet};

use chrono::{DateTime, Utc};
use serde::Serialize;

use crate::fleet_plan::{PlanSlot, StoredPlan};
use crate::steering_flexibility::{reach, Flexibility};

/// The payload type of an import limit (OpenADR 3 `IMPORT_CAPACITY_LIMIT`, kW).
pub const IMPORT_LIMIT: &str = "IMPORT_CAPACITY_LIMIT";

/// How far ahead an effect is compared, in hours: two days, the longest plan horizon in the lab.
pub const EFFECT_HOURS: usize = 48;

/// The hours an effect is compared on: `hours` (at most [`EFFECT_HOURS`]) back-to-back hours from
/// the next full hour after `now`.
pub fn hour_grid(now: DateTime<Utc>, hours: usize) -> Vec<(DateTime<Utc>, DateTime<Utc>)> {
    let hour = chrono::Duration::hours(1);
    let first = chrono::DurationRound::duration_trunc(now, hour).unwrap_or(now) + hour;
    (0..hours.min(EFFECT_HOURS) as i32)
        .map(|i| (first + hour * i, first + hour * (i + 1)))
        .collect()
}

/// One hour of one VEN: its net planned power (kW, positive = import) before and after.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct HourEffect {
    pub start: DateTime<Utc>,
    pub end: DateTime<Utc>,
    pub before_kw: f64,
    pub after_kw: f64,
}

/// What one asset of a VEN moved over the compared hours: the energy it planned more of and less
/// of, kept apart so a shift and a cut read differently.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AssetMove {
    pub asset: String,
    pub added_kwh: f64,
    pub removed_kwh: f64,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct VenEffect {
    pub ven: String,
    pub before_plan_id: Option<String>,
    pub after_plan_id: Option<String>,
    /// The VEN works to another plan than before the signal.
    pub replanned: bool,
    pub hours: Vec<HourEffect>,
    pub assets: Vec<AssetMove>,
    /// After minus before over the compared hours (kWh, net import).
    pub net_change_kwh: f64,
    /// What the after plan costs more than the before plan over the compared hours, each at the
    /// tariffs it was planned with (EUR); `None` when a plan does not carry its tariffs.
    pub extra_cost_eur: Option<f64>,
}

/// The freedom score, in the operator's order: the envelope width (for limits: the reachable
/// import the limits take away, smaller is wider), the VEN-hours touched, the extra cost.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Freedom {
    pub envelope_cut_kwh: Option<f64>,
    pub ven_hours_touched: f64,
    pub extra_cost_eur: Option<f64>,
}

/// One VEN's plan over one hour, when its slots cover the hour whole.
struct HourMeans {
    net_kw: f64,
    cost_eur: Option<f64>,
    assets: BTreeMap<String, f64>,
}

/// The plan's means over `[start, end)`, each slot weighted by the part of it inside: a VEN's slots
/// start at the minute it planned (10 and 15 minutes from :35, say), so they cross the hour's
/// edges. None unless the slots cover the whole span.
fn hour_means(slots: &[PlanSlot], start: DateTime<Utc>, end: DateTime<Utc>) -> Option<HourMeans> {
    let seconds = |s: &PlanSlot| (s.end.min(end) - s.start.max(start)).num_seconds().max(0) as f64;
    let inside: Vec<_> = slots.iter().filter(|s| seconds(s) > 0.0).collect();
    let total: f64 = inside.iter().map(|s| seconds(s)).sum();
    if inside.is_empty() || total < (end - start).num_seconds() as f64 {
        return None;
    }
    let net_kw = inside
        .iter()
        .map(|s| (s.net_import_kw - s.net_export_kw) * seconds(s))
        .sum::<f64>()
        / total;
    let cost_eur = inside
        .iter()
        .map(|s| {
            let paid = s.net_import_kw * s.import_tariff_eur_kwh?;
            let earned = s.net_export_kw * s.export_tariff_eur_kwh.unwrap_or(0.0);
            Some((paid - earned) * seconds(s) / 3600.0)
        })
        .sum::<Option<f64>>();
    let mut assets: BTreeMap<String, f64> = BTreeMap::new();
    for s in &inside {
        for (asset, kw) in &s.planned_kw_by_asset {
            *assets.entry(asset.clone()).or_default() += kw * seconds(s) / total;
        }
    }
    Some(HourMeans {
        net_kw,
        cost_eur,
        assets,
    })
}

/// One VEN's plan before the signal against its plan now, over the hours of `grid` both cover.
pub fn ven_effect(
    ven: &str,
    before: Option<&StoredPlan>,
    after: Option<&StoredPlan>,
    grid: &[(DateTime<Utc>, DateTime<Utc>)],
) -> VenEffect {
    let mut hours = vec![];
    let mut moves: BTreeMap<String, (f64, f64)> = BTreeMap::new();
    let mut extra_cost = Some(0.0);
    if let (Some(b), Some(a)) = (before, after) {
        for &(start, end) in grid {
            let (Some(hb), Some(ha)) = (
                hour_means(&b.slots, start, end),
                hour_means(&a.slots, start, end),
            ) else {
                continue;
            };
            let h = (end - start).num_seconds() as f64 / 3600.0;
            let names: BTreeSet<&String> = hb.assets.keys().chain(ha.assets.keys()).collect();
            for name in names {
                let d = (ha.assets.get(name).copied().unwrap_or(0.0)
                    - hb.assets.get(name).copied().unwrap_or(0.0))
                    * h;
                let m = moves.entry(name.clone()).or_default();
                if d > 0.0 {
                    m.0 += d;
                } else {
                    m.1 -= d;
                }
            }
            extra_cost = match (extra_cost, ha.cost_eur, hb.cost_eur) {
                (Some(sum), Some(ca), Some(cb)) => Some(sum + ca - cb),
                _ => None,
            };
            hours.push(HourEffect {
                start,
                end,
                before_kw: hb.net_kw,
                after_kw: ha.net_kw,
            });
        }
    }
    // No hour compared is no cost known, not a cost of zero.
    let extra_cost_eur = if hours.is_empty() { None } else { extra_cost };
    let net_change_kwh = hours
        .iter()
        .map(|h| (h.after_kw - h.before_kw) * (h.end - h.start).num_seconds() as f64 / 3600.0)
        .sum();
    VenEffect {
        ven: ven.to_string(),
        before_plan_id: before.map(|p| p.plan_id.clone()),
        after_plan_id: after.map(|p| p.plan_id.clone()),
        replanned: match (before, after) {
            (Some(b), Some(a)) => b.plan_id != a.plan_id,
            (None, Some(_)) => true,
            _ => false,
        },
        assets: moves
            .into_iter()
            .filter(|(_, (add, rem))| *add > 1e-9 || *rem > 1e-9)
            .map(|(asset, (added_kwh, removed_kwh))| AssetMove {
                asset,
                added_kwh,
                removed_kwh,
            })
            .collect(),
        net_change_kwh,
        hours,
        extra_cost_eur,
    }
}

/// VEN-hours a signal touches: the hours of its bounded intervals, once per targeted VEN.
pub fn ven_hours_touched(
    intervals: &[(DateTime<Utc>, DateTime<Utc>)],
    targeted_vens: usize,
) -> f64 {
    intervals
        .iter()
        .map(|(s, e)| (*e - *s).num_seconds() as f64 / 3600.0)
        .sum::<f64>()
        * targeted_vens as f64
}

/// The reachable import a limit event takes away (kWh): per interval and targeted VEN, how far the
/// limit sits below the highest import the VEN reports it could reach. `None` when no targeted VEN
/// has reported its reach for any limited hour.
pub fn envelope_cut_kwh(
    limits: &[(DateTime<Utc>, DateTime<Utc>, f64)],
    vens: &[String],
    flex: &BTreeMap<String, Flexibility>,
) -> Option<f64> {
    let cuts: Vec<f64> = limits
        .iter()
        .flat_map(|&(start, end, kw)| {
            vens.iter().filter_map(move |v| {
                let highest = reach(flex.get(v)?, start, end).1?;
                Some((highest - kw).max(0.0) * (end - start).num_seconds() as f64 / 3600.0)
            })
        })
        .collect();
    (!cuts.is_empty()).then(|| cuts.iter().sum())
}

/// The extra cost over the VENs that compared any hour; unknown when none did or when one of them
/// cannot be priced, never a zero that only means "nothing was compared".
fn fleet_extra_cost(effects: &[VenEffect]) -> Option<f64> {
    let compared: Vec<_> = effects.iter().filter(|e| !e.hours.is_empty()).collect();
    if compared.is_empty() {
        return None;
    }
    compared.iter().map(|e| e.extra_cost_eur).sum()
}

/// The score over every VEN's effect.
pub fn freedom(
    effects: &[VenEffect],
    ven_hours_touched: f64,
    envelope_cut_kwh: Option<f64>,
) -> Freedom {
    Freedom {
        envelope_cut_kwh,
        ven_hours_touched,
        extra_cost_eur: fleet_extra_cost(effects),
    }
}

/// One hour of the fleet: the sum over the VENs both of whose plans cover it.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct FleetHour {
    pub start: DateTime<Utc>,
    pub end: DateTime<Utc>,
    pub before_kw: f64,
    pub after_kw: f64,
    pub vens: usize,
}

/// What a signal did: per targeted VEN, the fleet sum per hour, and the freedom score.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SignalEffect {
    pub since: DateTime<Utc>,
    pub vens: Vec<VenEffect>,
    pub fleet: Vec<FleetHour>,
    pub freedom: Freedom,
}

/// The signal in the terms the effect reads: when it changed, the VENs it reaches
/// (`ven_targets::reached_vens`, so a tag counts; empty = every VEN), its bounded intervals, and
/// the import limit of each interval that carries one.
pub struct Signal<'a> {
    pub since: DateTime<Utc>,
    pub vens: &'a [String],
    pub intervals: &'a [(DateTime<Utc>, DateTime<Utc>)],
    pub limits: &'a [(DateTime<Utc>, DateTime<Utc>, f64)],
}

/// The fleet sum per hour over the VENs' effects, keeping only hours some VEN compared.
pub fn fleet_hours(effects: &[VenEffect]) -> Vec<FleetHour> {
    let mut by_hour: BTreeMap<DateTime<Utc>, FleetHour> = BTreeMap::new();
    for h in effects.iter().flat_map(|e| &e.hours) {
        let f = by_hour.entry(h.start).or_insert(FleetHour {
            start: h.start,
            end: h.end,
            before_kw: 0.0,
            after_kw: 0.0,
            vens: 0,
        });
        f.before_kw += h.before_kw;
        f.after_kw += h.after_kw;
        f.vens += 1;
    }
    by_hour.into_values().collect()
}

/// The whole effect of one signal, from the plans stored just before it and the plans now.
pub fn effect(
    signal: &Signal,
    before: &[StoredPlan],
    after: &[StoredPlan],
    known: &[String],
    flex: &BTreeMap<String, Flexibility>,
    grid: &[(DateTime<Utc>, DateTime<Utc>)],
) -> SignalEffect {
    let vens: Vec<String> = if signal.vens.is_empty() {
        known.to_vec()
    } else {
        signal.vens.to_vec()
    };
    let of = |plans: &'_ [StoredPlan], v: &str| plans.iter().find(|p| p.ven_name == v).cloned();
    let effects: Vec<VenEffect> = vens
        .iter()
        .map(|v| ven_effect(v, of(before, v).as_ref(), of(after, v).as_ref(), grid))
        .collect();
    let touched = ven_hours_touched(signal.intervals, vens.len());
    let cut = if signal.limits.is_empty() {
        None
    } else {
        envelope_cut_kwh(signal.limits, &vens, flex)
    };
    SignalEffect {
        since: signal.since,
        fleet: fleet_hours(&effects),
        freedom: freedom(&effects, touched, cut),
        vens: effects,
    }
}

#[cfg(test)]
#[path = "signal_effect_tests.rs"]
mod tests;
