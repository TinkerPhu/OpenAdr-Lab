//! R-146: "how much of a PV surplus does this EV take" has two answers. The planning objective's
//! surplus overlay (`arbiter_levers::apply_ev_lever_opportunistic`, reached through
//! `dispatcher::apply_surplus_ev_overlay`) and the opportunistic objective's pass
//! (`opportunistic::opportunistic_pass`, from the EV's declared response). This test puts both
//! on the same snapshots: plugged or not, below or at target, a surplus under the dead band, under
//! the minimum rate, at it, between, at and above the maximum, with a battery or a heater beside the
//! EV, and with the EV already charging. Both answers agreed in every case (2026-12-19), and the
//! overlay now takes each EV's share through the pass's `allocate`; the test still guards what
//! the two do not share (how each finds the surplus it offers), so a change that makes them part
//! shows up here.
//! Snapshots come from real assets via `SimState`.

use std::collections::{BTreeSet, HashMap};

use super::super::arbiter_levers::apply_ev_lever_opportunistic;
use super::super::{ArbiterTick, EvOverlay, EvOverlays};
use super::opportunistic_pass;
use crate::controller::SimSnapshot;
use crate::entities::asset_params::{
    AssetParams, BaseLoadParams, BatteryParams, EvParams, HeaterParams, PvParams,
};
use crate::entities::planner_params::PlannerObjective;

const BASE_LOAD_KW: f64 = 0.5;

/// What else the site holds besides PV, the base load and the EV.
#[derive(Clone, Copy)]
enum Others {
    None,
    /// A half-full battery.
    Battery,
    /// A heater two degrees above its minimum, so it may take a surplus.
    Heater,
}

/// PV, a base load and an EV in the given state, drawing `ev_kw` now, plus `others`.
fn site(soc_frac: f64, target_frac: f64, plugged: bool, others: Others) -> SimSnapshot {
    site_drawing(soc_frac, target_frac, plugged, others, 0.0)
}

fn site_drawing(
    soc_frac: f64,
    target_frac: f64,
    plugged: bool,
    others: Others,
    ev_kw: f64,
) -> SimSnapshot {
    let mut params = vec![AssetParams::Ev(EvParams {
        initial_soc_frac: soc_frac,
        soc_target_frac: target_frac,
        ..EvParams::default()
    })];
    match others {
        Others::None => {}
        Others::Battery => params.push(AssetParams::Battery(BatteryParams {
            initial_soc_frac: 0.5,
            ..BatteryParams::default()
        })),
        Others::Heater => params.push(AssetParams::Heater(HeaterParams {
            temp_initial_c: HeaterParams::default().temp_min_c + 2.0,
            ..HeaterParams::default()
        })),
    }
    params.push(AssetParams::Pv(PvParams::default()));
    params.push(AssetParams::BaseLoad(BaseLoadParams::default()));
    let mut sim = crate::simulator::SimState::from_params(&params, chrono::Utc::now());
    if let Some(entry) = sim.asset_mut(crate::ids::ASSET_EV) {
        if let crate::assets::AssetState::Ev(s) = &mut entry.state {
            s.actual_power_kw = ev_kw;
            s.pending_command_kw = ev_kw;
            s.plugged = plugged;
        }
    }
    sim.to_sim_snapshot()
}

/// Both answers for `surplus_kw` above the base load: (overlay, opportunistic pass) EV setpoint.
fn both(sim: &SimSnapshot, surplus_kw: f64) -> (f64, f64) {
    let live: HashMap<String, f64> = [
        (
            crate::ids::ASSET_PV.to_string(),
            -(surplus_kw + BASE_LOAD_KW),
        ),
        (crate::ids::ASSET_BASE_LOAD.to_string(), BASE_LOAD_KW),
    ]
    .into();
    let base = sim.default_setpoints_kw();

    let offered: EvOverlays = HashMap::from([(
        crate::ids::ASSET_EV.to_string(),
        EvOverlay {
            plan_allocates: false,
            enabled: true,
        },
    )]);
    let mut overlay_setpoints = base.clone();
    apply_ev_lever_opportunistic(&mut overlay_setpoints, sim, &live, &offered);

    let no_overlay = EvOverlays::new();
    let bridge = HashMap::new();
    let tick = ArbiterTick {
        sim,
        plan_slot: None,
        objective: PlannerObjective::Opportunistic,
        ev_overlay: &no_overlay,
        live_kw: &live,
        live_released_kw: None,
        alert_active: false,
        limit_target_kw: None,
        prev_bridge_kw_by_asset: &bridge,
    };
    let pass = opportunistic_pass(&tick, &base, &BTreeSet::new());
    (
        overlay_setpoints
            .get(crate::ids::ASSET_EV)
            .copied()
            .unwrap_or(0.0),
        pass.setpoints
            .get(crate::ids::ASSET_EV)
            .copied()
            .unwrap_or(0.0),
    )
}

#[test]
fn ev_surplus_answers_of_the_overlay_and_the_opportunistic_pass() {
    let max_kw = EvParams::default().max_charge_kw;
    let min_kw = EvParams::default().min_charge_kw;
    let cases: Vec<(&str, SimSnapshot, f64)> = vec![
        (
            "plugged, below target, surplus under the dead band",
            site(0.4, 0.8, true, Others::None),
            0.05,
        ),
        (
            "plugged, below target, surplus under the minimum rate",
            site(0.4, 0.8, true, Others::None),
            min_kw * 0.7,
        ),
        (
            "plugged, below target, surplus at the minimum rate",
            site(0.4, 0.8, true, Others::None),
            min_kw,
        ),
        (
            "plugged, below target, surplus between min and max",
            site(0.4, 0.8, true, Others::None),
            3.0,
        ),
        (
            "plugged, below target, surplus at the max rate",
            site(0.4, 0.8, true, Others::None),
            max_kw,
        ),
        (
            "plugged, below target, surplus above the max rate",
            site(0.4, 0.8, true, Others::None),
            max_kw + 4.0,
        ),
        (
            "plugged, at target",
            site(0.8, 0.8, true, Others::None),
            3.0,
        ),
        ("unplugged", site(0.4, 0.8, false, Others::None), 3.0),
        (
            "with a battery, surplus between min and max",
            site(0.4, 0.8, true, Others::Battery),
            3.0,
        ),
        (
            "with a battery, surplus above the EV's max",
            site(0.4, 0.8, true, Others::Battery),
            max_kw + 4.0,
        ),
        (
            "with a heater, surplus between min and max",
            site(0.4, 0.8, true, Others::Heater),
            3.0,
        ),
        (
            "with a heater, surplus above the EV's max",
            site(0.4, 0.8, true, Others::Heater),
            max_kw + 4.0,
        ),
        (
            "already charging at 2 kW, surplus 3 kW",
            site_drawing(0.4, 0.8, true, Others::None, 2.0),
            3.0,
        ),
    ];
    let expected_kw = [
        0.0, 0.0, min_kw, 3.0, max_kw, max_kw, 0.0, 0.0, 3.0, max_kw, 3.0, max_kw, 3.0,
    ];
    assert_eq!(cases.len(), expected_kw.len());
    for ((name, sim, surplus_kw), want_kw) in cases.iter().zip(expected_kw) {
        let (overlay_kw, pass_kw) = both(sim, *surplus_kw);
        assert!(
            (overlay_kw - pass_kw).abs() < 1e-9,
            "{name}: the overlay says {overlay_kw} kW, the opportunistic pass {pass_kw} kW"
        );
        assert!(
            (overlay_kw - want_kw).abs() < 1e-9,
            "{name}: both say {overlay_kw} kW, expected {want_kw} kW"
        );
    }
}
