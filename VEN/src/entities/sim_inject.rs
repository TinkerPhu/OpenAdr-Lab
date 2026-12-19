use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// Default manual-override decay time constant (seconds) — reproduces the
/// pre-`pv-competence-consolidation` default exactly (old encoding: `pv_alpha=0.1`,
/// reference step `300s`; `tau = -300 / ln(1 - 0.1) ≈ 2847.37`, written as a literal because
/// a `const` cannot call `f64::ln`; pinned to that formula by the test below). The one default:
/// the live tick (through this inject), `TickInputs::new`, the opportunistic forecast and the
/// PV array's own serde default (`assets::pv::default_tau_s`) all read it (R-158).
pub(crate) const DEFAULT_PV_TAU_S: f64 = 2847.37;

/// Default base-load EMA decay factor, the base load's counterpart of `DEFAULT_PV_TAU_S`: what
/// the inject starts with and what a `null` in POST /sim/inject resets it to.
pub(crate) const DEFAULT_BASE_LOAD_ALPHA: f64 = 0.1;

/// Simulation injection state — set via POST /sim/inject.
/// Three injection behaviours:
/// - A (one-shot): applied once to physics state, then cleared automatically.
/// - B (frozen + EMA return): held while active; EMA-blended back to natural model on release.
/// - C (frozen + snap): held while active; snaps to profile default on release.
#[derive(Clone, Debug, Serialize, Deserialize, TS)]
pub struct SimInjectState {
    // Behaviour A — one-shot (cleared after application to physics state)
    pub battery_soc: Option<f64>,
    pub ev_soc: Option<f64>,
    pub heater_temp_c: Option<f64>,
    // Behaviour B — frozen + EMA return on release
    pub pv_irradiance: Option<f64>,
    /// Decay time constant (seconds) for the return to the natural model after release —
    /// `pv-competence-consolidation` D7. Default `≈2847.4s` reproduces the pre-D7 default
    /// behavior exactly (old encoding: `pv_alpha=0.1`, reference step `300s`).
    pub pv_tau_s: f64,
    pub base_load_kw: Option<f64>, // one-shot: offset stored in smoothing state, then cleared
    pub base_load_alpha: f64,      // default DEFAULT_BASE_LOAD_ALPHA
    // Behaviour C — frozen while active, snap to profile default on release
    pub ev_plugged: Option<bool>,
    pub ev_soc_target: Option<f64>,
    pub heater_setpoint_c: Option<f64>,
    pub heater_temp_min_c: Option<f64>,
    pub heater_temp_max_c: Option<f64>,
    /// Manual stand-in for a VTN emergency-curtailment directive (no such directive is
    /// wired in yet — see `docs/architecture/VEN_ARCHITECTURE.md`'s Heater section).
    pub heater_emergency_curtail: Option<bool>,
    /// Manual stand-in for a VTN emergency-absorption directive (ibid).
    pub heater_emergency_absorb: Option<bool>,
    pub ambient_temp_c: Option<f64>,
    pub grid_import_limit_kw: Option<f64>,
    pub grid_export_limit_kw: Option<f64>,
    /// Manual/operator PV generation ceiling (kW, positive magnitude) — a device-level cap on
    /// the PV inverter's own output, not the site's net grid export (see `grid_export_limit_kw`
    /// for that). Feeds into `resolve_pv_generation_limit_kw` as the `Manual` source, alongside
    /// plan/VTN-capacity/arbiter.
    pub pv_generation_limit_kw: Option<f64>,
    // Behaviour D — planning-only override (no physics effect, no replan trigger)
    pub pv_plan_kw: Option<f64>,
}

impl Default for SimInjectState {
    fn default() -> Self {
        Self {
            battery_soc: None,
            ev_soc: None,
            heater_temp_c: None,
            pv_irradiance: None,
            pv_tau_s: DEFAULT_PV_TAU_S,
            base_load_kw: None,
            base_load_alpha: DEFAULT_BASE_LOAD_ALPHA,
            ev_plugged: None,
            ev_soc_target: None,
            heater_setpoint_c: None,
            heater_temp_min_c: None,
            heater_temp_max_c: None,
            heater_emergency_curtail: None,
            heater_emergency_absorb: None,
            ambient_temp_c: None,
            grid_import_limit_kw: None,
            grid_export_limit_kw: None,
            pv_generation_limit_kw: None,
            pv_plan_kw: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_pv_tau_s_matches_the_worked_conversion_from_the_old_encoding() {
        let exact = -300.0_f64 / (1.0_f64 - 0.1).ln();
        assert!(
            (DEFAULT_PV_TAU_S - exact).abs() < 0.01,
            "DEFAULT_PV_TAU_S={DEFAULT_PV_TAU_S} must match -300/ln(0.9)={exact}"
        );
    }
}
