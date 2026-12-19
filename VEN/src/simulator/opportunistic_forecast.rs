//! The opportunistic objective's forecast (openspec `opportunistic-objective` D6): a clone of
//! the site stepped through the planner's slots with the decision the live tick makes.
//!
//! Per slot it builds the snapshot, feeds the PV and base load the plan forecasts as measured
//! readings, reads the requests in force at the
//! slot start, the scheduled import limit and the alert windows, runs
//! `controller::arbiter::opportunistic_step`, the live tick's own decision, resolves the PV
//! generation limit as the live tick does (`controller::comms_loss::pv_generation_limit`: the
//! scheduled export limit and the arbiter's tightening, R-148), and steps `SimState::tick` over
//! the slot's length with `now` at the slot start (so each EV's usage schedule decides when it
//! is plugged, as it does live). One evaluation per slot. Reads only
//! what it is given: it never touches live state, and owns no rule of its own.
//!
//! The clone starts without override offsets: the PV and base-load series it is fed are those
//! assets' own forecasts (`PvInverter::uncurtailed_power_kw_at`, `BaseLoad::forecast_kw_at`),
//! which already carry a live offset fading as the live tick fades it, and each asset adds its
//! offset to a measured reading. Keeping the clone's offsets would count them twice (and the
//! plan's PV below its forecast reads to the live tick as plan curtailment).

use chrono::{DateTime, Utc};
use std::collections::HashMap;

use crate::controller::arbiter::{
    self, limit, DispatchStages, OpportunisticRequests, OverlayEnabled,
};
use crate::controller::dispatcher::ResolvedPvGenerationLimit;
use crate::controller::forecast_trace::{ForecastGrid, ForecastTrace};
use crate::entities::capacity::{
    tightest_capacity_limit, AlertWindow, CapacitySnapshot, DispatchWindow,
};
use crate::entities::capacity_curve::CommitmentDirection;
use crate::entities::planner_params::PlannerObjective;
use crate::entities::sim_inject::SimInjectState;

use super::{AssetTickFeeds, PreviewSettings, SimState, TickInputs};

/// What the user has asked of the site at one instant, as the live tick reads it.
#[derive(Debug, Clone, Default)]
pub struct SlotRequests {
    pub requests: OpportunisticRequests,
    /// Each EV's opportunistic toggle (its user's switch, paused by its own session).
    pub ev_surplus_switch_on: OverlayEnabled,
    /// Departure of the session each EV is serving.
    pub ev_departure_by_asset: HashMap<String, DateTime<Utc>>,
}

/// What the grid and the user say over the horizon.
pub struct ForecastSite<'a> {
    pub capacity_schedule: &'a [CapacitySnapshot],
    pub dispatch_windows: &'a [DispatchWindow],
    pub alert_windows: &'a [AlertWindow],
    pub limit_enforcement_enabled: bool,
    /// The requests in force at an instant.
    pub requests_at: &'a dyn Fn(DateTime<Utc>) -> SlotRequests,
}

/// Step `sim` through `grid` and record what every asset does.
pub fn opportunistic_forecast(
    mut sim: SimState,
    grid: &ForecastGrid,
    site: &ForecastSite,
) -> ForecastTrace {
    sim.pv_smoothing.irradiance_offset = 0.0;
    for smoothing in sim.base_load_smoothing.values_mut() {
        smoothing.load_offset_kw = 0.0;
    }
    let n = grid.slot_start.len();
    let mut trace = ForecastTrace::default();
    let mut limit_incumbent: Option<String> = None;
    record_states(&sim, &mut trace);
    for t in 0..n {
        let (now, dt_s) = (grid.slot_start[t], grid.slot_s[t]);
        let feeds = AssetTickFeeds {
            measured_kw: grid
                .forecast_kw_by_asset
                .iter()
                .map(|(id, kw)| (id.clone(), kw[t]))
                .collect(),
            ..AssetTickFeeds::default()
        };
        let slot = (site.requests_at)(now);
        let decision = slot_decision(
            &sim,
            &feeds,
            &slot,
            site,
            now,
            dt_s,
            limit_incumbent.as_deref(),
        );
        limit_incumbent = decision.limit_incumbent;
        sim.tick(TickInputs {
            pv_generation_limit_override: decision.pv_limit.limit_kw,
            pv_curtailment_source: decision.pv_limit.source,
            heater_emergency_by_asset: decision.heater_emergency_by_asset,
            ev_departure_by_asset: slot.ev_departure_by_asset,
            request_targets: slot.requests.targets,
            feeds,
            ..TickInputs::new(dt_s, now, decision.setpoints)
        });
        record_slot(&sim, &mut trace);
        record_states(&sim, &mut trace);
    }
    trace
}

/// What one slot's decision commands.
#[derive(Debug)]
pub(crate) struct SlotDecision {
    pub setpoints: HashMap<String, f64>,
    /// Each heater's emergency modes.
    pub heater_emergency_by_asset: HashMap<String, (Option<bool>, Option<bool>)>,
    /// The PV generation limit the slot runs under, and which source set it.
    pub pv_limit: ResolvedPvGenerationLimit,
    /// The limit pass's lever, carried to the next slot.
    pub limit_incumbent: Option<String>,
}

/// One slot's decision: the live tick's opportunistic step on this slot's snapshot, and the PV
/// generation limit the live tick would resolve around it. The forecast has no sim injects, so
/// its limits come from the schedule alone.
pub(crate) fn slot_decision(
    sim: &SimState,
    feeds: &AssetTickFeeds,
    slot: &SlotRequests,
    site: &ForecastSite,
    now: DateTime<Utc>,
    dt_s: f64,
    limit_incumbent: Option<&str>,
) -> SlotDecision {
    let snap = sim.to_sim_snapshot();
    let no_injects = SimInjectState::default();
    let pv_limit = |arbiter_tighten_kw| {
        crate::controller::comms_loss::pv_generation_limit(
            &snap,
            None,
            site.capacity_schedule,
            &no_injects,
            now,
            arbiter_tighten_kw,
            None,
        )
    };
    let (live_kw, released_kw) = sim.live_previews(
        now,
        dt_s,
        pv_limit(None).limit_kw,
        PreviewSettings::from_inject(&no_injects),
        feeds,
    );
    let thermostat_kw = sim.thermostat_setpoints_kw(None);
    let defaults =
        crate::controller::dispatcher::build_setpoints_without_plan(&snap, &thermostat_kw);
    let alert_active = lab_core::time_window::any_covering(site.alert_windows, now);
    let capacity_limit_kw = tightest_capacity_limit(
        site.capacity_schedule,
        CommitmentDirection::Import,
        now,
        now,
    )
    .map(|l| l.limit_kw);
    let hard_limit_kw = limit::hard_import_limit_kw(capacity_limit_kw, alert_active)
        .filter(|_| site.limit_enforcement_enabled);
    let switch_on = |id: &str| slot.ev_surplus_switch_on.of(id);
    let ev_overlay = arbiter::ev_overlays(&snap, None, now, switch_on);
    let no_bridges = HashMap::new();
    let tick = arbiter::ArbiterTick {
        sim: &snap,
        plan_slot: None,
        objective: PlannerObjective::Opportunistic,
        ev_overlay: &ev_overlay,
        live_kw: &live_kw,
        live_released_kw: Some(&released_kw),
        alert_active,
        limit_target_kw: limit::limit_target_kw(hard_limit_kw, limit_incumbent),
        prev_bridge_kw_by_asset: &no_bridges,
    };
    let stages = DispatchStages {
        dispatch_windows: site.dispatch_windows,
        alert_windows: site.alert_windows,
        comms_loss: None,
        limit_incumbent_lever: limit_incumbent,
    };
    let outcome =
        arbiter::opportunistic_step(&tick, defaults, &slot.requests, switch_on, now, &stages);
    let emergency =
        arbiter::heater_emergency_modes(&Default::default(), &outcome.heater_emergency_mode, &snap);
    SlotDecision {
        pv_limit: pv_limit(outcome.pv_generation_limit_tighten_kw),
        limit_incumbent: outcome.limit.as_ref().and_then(|l| l.active_lever.clone()),
        setpoints: outcome.setpoints,
        heater_emergency_by_asset: emergency,
    }
}

/// What every asset drew in the slot just stepped, and the site's import and export.
fn record_slot(sim: &SimState, trace: &mut ForecastTrace) {
    let snap = sim.to_sim_snapshot();
    for (id, asset) in &snap.assets {
        trace
            .net_kw_by_asset
            .entry(id.clone())
            .or_default()
            .push(asset.power_kw);
    }
    let net_kw = snap.grid.net_power_kw;
    trace.import_kw.push(net_kw.max(0.0));
    trace.export_kw.push((-net_kw).max(0.0));
}

/// Every asset's state at this step boundary.
fn record_states(sim: &SimState, trace: &mut ForecastTrace) {
    for (id, asset) in &sim.to_sim_snapshot().assets {
        trace
            .states_by_asset
            .entry(id.clone())
            .or_default()
            .push(asset.values.clone());
    }
}

#[cfg(test)]
#[path = "tests/opportunistic_forecast_tests.rs"]
mod tests;
