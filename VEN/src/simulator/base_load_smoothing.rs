//! `BaseLoadSmoothingState`: the base load's Behaviour-B offset between ticks and its one decay
//! formula, the base load's counterpart of `pv_smoothing.rs`. The live tick advances it
//! (`SimState::tick`), the tick preview reads it (`peek_base_load_kw`) and the base load's own
//! forecast fades it with the same formula (`BaseLoad::forecast_kw_at`). Split out of
//! `simulator/mod.rs` for the file-size cap.

use serde::{Deserialize, Serialize};

/// Tracks the user-induced base load perturbation between ticks.
///
/// While the user drags the base load slider, the offset is set to
/// `slider_value − baseline_kw_profile`. After release the offset decays
/// exponentially (EMA with factor `base_load_alpha`) until it reaches zero.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct BaseLoadSmoothingState {
    /// Perturbation above (or below) the profile baseline (kW). Zero = no override.
    pub load_offset_kw: f64,
}

impl BaseLoadSmoothingState {
    /// Alpha decay factor shared by all Behaviour B controls. Converts per-plan-step
    /// alpha (one step = 300 s) to a per-tick factor so the offset reaches
    /// (1−alpha) × original after exactly one plan step, matching the forecast
    /// formula exp(−t/tau_s).
    const PLAN_STEP_S: f64 = 300.0;

    /// Apply this tick's forced value (if any) or decay the offset, returning the
    /// resulting baseline (kW, never negative). Mirrors `PvSmoothingState::update`.
    pub fn update(
        &mut self,
        forced_kw: Option<f64>,
        natural_base_kw: f64,
        dt_s: f64,
        base_load_alpha: f64,
    ) -> f64 {
        self.load_offset_kw =
            self.next_offset_kw(forced_kw, natural_base_kw, dt_s, base_load_alpha);
        Self::baseline_kw(natural_base_kw, self.load_offset_kw)
    }

    /// `offset_kw` after `elapsed_s` of decay at EMA factor `base_load_alpha` per plan step: the
    /// one decay formula, read by the live tick (`next_offset_kw`) and by the base load's own
    /// forecast (`BaseLoad::forecast_kw_at`). No snap to zero here; `next_offset_kw` applies it.
    pub fn decayed_offset_kw(offset_kw: f64, elapsed_s: f64, base_load_alpha: f64) -> f64 {
        offset_kw * (1.0 - base_load_alpha).powf(elapsed_s / Self::PLAN_STEP_S)
    }

    /// Combine the natural load with a resolved offset. Trivial, but shared with
    /// `SimState::peek_base_load_kw` on purpose: a missing clamp in one of two
    /// hand-copied implementations is exactly the bug this change was fixing on
    /// the PV side (see `PvInverter::resolve_power_kw`).
    pub fn baseline_kw(natural_base_kw: f64, offset_kw: f64) -> f64 {
        (natural_base_kw + offset_kw).max(0.0)
    }

    /// Pure counterpart of `update` — see `PvSmoothingState::next_offset` for why
    /// the pure/mutating split exists (`peek_base_load_kw` previews a tick without
    /// advancing state).
    pub fn next_offset_kw(
        &self,
        forced_kw: Option<f64>,
        natural_base_kw: f64,
        dt_s: f64,
        base_load_alpha: f64,
    ) -> f64 {
        if let Some(forced_kw) = forced_kw {
            return forced_kw - natural_base_kw;
        }
        let decayed = Self::decayed_offset_kw(self.load_offset_kw, dt_s, base_load_alpha);
        if decayed.abs() < 0.005 {
            0.0
        } else {
            decayed
        }
    }
}
