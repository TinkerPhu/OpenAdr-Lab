//! What the arbiter takes as this step's uncontrollable power: each PV array's and each base
//! load's output, previewed before `tick()` mutates anything (`ArbiterTick::live_kw` and
//! `live_released_kw`). The live tick and the opportunistic forecast both read theirs here, so
//! the forecast's decision sees the PV and base load the live one would. Reads only the sim and
//! what it is given; owns no rule of its own (the arithmetic is `peek_pv` and
//! `peek_base_load_kw`).

use chrono::{DateTime, Utc};
use std::collections::HashMap;

use super::{AssetTickFeeds, SimState};

/// The sim settings a preview reads: the injected irradiance and base load, if any, and the
/// smoothing constants they decay with.
#[derive(Debug, Clone, Copy)]
pub struct PreviewSettings {
    pub pv_irradiance_override: Option<f64>,
    pub pv_tau_s: f64,
    pub base_load_kw_override: Option<f64>,
    pub base_load_alpha: f64,
}

impl PreviewSettings {
    /// The live tick's: whatever the sim inject holds.
    pub fn from_inject(inject: &crate::entities::sim_inject::SimInjectState) -> Self {
        Self {
            pv_irradiance_override: inject.pv_irradiance,
            pv_tau_s: inject.pv_tau_s,
            base_load_kw_override: inject.base_load_kw,
            base_load_alpha: inject.base_load_alpha,
        }
    }

    /// The forecast's: nothing injected, the tick's default smoothing (`TickInputs::new`).
    pub fn without_injects() -> Self {
        Self {
            pv_irradiance_override: None,
            pv_tau_s: super::tick_inputs::DEFAULT_PV_TAU_S,
            base_load_kw_override: None,
            base_load_alpha: super::tick_inputs::DEFAULT_BASE_LOAD_ALPHA,
        }
    }
}

impl SimState {
    /// Each PV array under the generation limit it holds now (what the tick will produce) and
    /// under `released_limit_kw` (≤ 0, `None` = unlimited: the limit without the arbiter's own
    /// tightening, what a released correction would face, R-88); each base load once, the same
    /// in both. One preview per array, so the two maps can only differ in the limit.
    pub fn live_previews(
        &self,
        now: DateTime<Utc>,
        dt_s: f64,
        released_limit_kw: Option<f64>,
        settings: PreviewSettings,
        feeds: &AssetTickFeeds,
    ) -> (HashMap<String, f64>, HashMap<String, f64>) {
        let (mut live, mut released) = (HashMap::new(), HashMap::new());
        for (entry, _) in self.iter_assets() {
            let id = entry.id.as_str();
            let (pv_override, tau_s) = (settings.pv_irradiance_override, settings.pv_tau_s);
            if let Some(preview) = self.peek_pv(id, now, dt_s, pv_override, tau_s, feeds) {
                live.insert(id.to_string(), preview.in_force_kw());
                released.insert(id.to_string(), preview.under_limit_kw(released_limit_kw));
            } else if let Some(kw) = self.peek_base_load_kw(
                id,
                now,
                dt_s,
                settings.base_load_kw_override,
                settings.base_load_alpha,
                feeds,
            ) {
                live.insert(id.to_string(), kw);
                released.insert(id.to_string(), kw);
            }
        }
        (live, released)
    }
}
