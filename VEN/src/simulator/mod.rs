mod base_load_preview;
pub mod capacity_headroom;
pub mod energy;
pub mod forecast;
mod grid_meter;
mod handle;
pub mod inject;
mod live_preview;
pub mod opportunistic_forecast;
pub mod persist;
pub mod plan_context;
pub mod power_model;
mod pv_preview;
pub(crate) mod pv_smoothing;
mod pv_snow;
mod recording;
pub mod site_headroom;
mod snapshot;
pub mod tick_inputs;

use chrono::{DateTime, Utc};
use rand::{rngs::StdRng, SeedableRng};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

use crate::assets::{
    Asset, AssetHistoryBuffer, AssetState, BaseLoad, Battery, EvCharger, Grid, Heater, PvInverter,
    ShiftableLoadAsset, TickOverrides,
};
use crate::entities::asset_params::AssetParams;
use energy::EnergyCounter;
pub use handle::SimHandle;
pub use live_preview::PreviewSettings;
pub use pv_smoothing::PvSmoothingState;
pub use tick_inputs::AssetTickFeeds;
pub use tick_inputs::TickInputs;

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
        let per_tick_factor = (1.0 - base_load_alpha).powf(dt_s / Self::PLAN_STEP_S);
        let decayed = self.load_offset_kw * per_tick_factor;
        if decayed.abs() < 0.005 {
            0.0
        } else {
            decayed
        }
    }
}

impl AssetEntry {
    /// A roster entry as it is when first added: nothing drawn yet, an empty energy counter
    /// and an empty history buffer. The one place an entry is assembled.
    pub fn new(id: String, state: AssetState, setpoint_kw: f64) -> Self {
        Self {
            id,
            state,
            setpoint_kw,
            last_power_kw: 0.0,
            energy: EnergyCounter::new(),
            history: default_history_buffer(),
        }
    }
}

/// One entry in the generic asset list.
/// Config is NOT stored here — it lives in `SimState.asset_configs` (parallel by index).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AssetEntry {
    pub id: String,
    /// Mutable physics state. Written by the dispatcher every tick.
    pub state: AssetState,
    /// Last commanded setpoint (kW, signed).
    pub setpoint_kw: f64,
    /// Actual power from the last tick (kW). Positive = import, negative = export.
    pub last_power_kw: f64,
    /// Cumulative energy for this asset since startup.
    pub energy: EnergyCounter,
    /// Per-asset history ring buffer. Initialized empty in CP1; wired in CP2.
    /// Ephemeral — not persisted to disk.
    #[serde(skip, default = "default_history_buffer")]
    pub history: AssetHistoryBuffer,
}

/// Grid-level totals derived by summing all asset powers. Power in kW, positive = import.
///
/// `serde(default)`: a persisted file that lacks a field (one written before the meter stored
/// kW names the three readings differently) still loads, and the next tick writes them.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct GridMeter {
    pub net_power_kw: f64,
    pub import_kw: f64,
    pub export_kw: f64,
    pub voltage_v: f64,
    pub import_kwh: f64,
    pub export_kwh: f64,
}

/// Full simulator state — persisted to disk.
///
/// No longer `#[derive(Debug)]`: `Box<dyn Asset>` doesn't implement `Debug`
/// (no supertrait bound requiring it — `AssetHandle` doesn't derive `Debug`
/// today, and adding the bound would force it to). Confirmed nothing
/// actually formats a whole `SimState` with `{:?}` before removing this.
#[derive(Clone, Serialize, Deserialize)]
pub struct SimState {
    /// Physics config — parallel to `assets` by index, loaded from profile.
    ///
    /// `#[serde(skip)]`: `Box<dyn Asset>` can't derive `Deserialize` (no way
    /// to know which concrete type a JSON blob names without extra tagging
    /// machinery). This is safe and, in fact, already how this field
    /// behaved before Spec A: `persist::load_with_params` unconditionally
    /// overwrites the deserialized value with `SimState::from_params(...)`'s
    /// fresh one immediately after every load
    /// (`loaded.asset_configs = fresh.asset_configs`) — the persisted value
    /// was already discarded, never actually used, kept only because
    /// `AssetConfig` happened to derive `Serialize`/`Deserialize`. Old
    /// persisted files with this field present still load fine — serde
    /// ignores unknown fields by default (no `deny_unknown_fields` here).
    #[serde(skip, default)]
    pub asset_configs: Vec<Box<dyn Asset>>,
    /// Mutable state + history for each asset.
    pub assets: Vec<AssetEntry>,
    pub grid: GridMeter,
    /// The site meter (`assets::Grid`): net power and VTN limits, updated each tick, with its
    /// history. Not an asset: not in `asset_configs` / `assets`, no `AssetKind`.
    #[serde(skip, default)]
    pub grid_asset: Grid,
    /// PV irradiance EMA state for Behaviour B smoothing. Ephemeral — resets on restart.
    #[serde(skip, default)]
    pub pv_smoothing: PvSmoothingState,
    /// Base load EMA state for Behaviour B smoothing, per base-load asset. Ephemeral — resets
    /// on restart.
    #[serde(skip, default)]
    pub base_load_smoothing: HashMap<String, BaseLoadSmoothingState>,
    pub last_tick: DateTime<Utc>,
    #[serde(skip, default = "StdRng::from_entropy")]
    pub rng: StdRng, // R-24: seeds power_model::random_voltage; reseeded fresh on load
}

/// The sum of every array's AC ceiling [kW] (`Asset::ac_ceiling_kw`), 0 without an array.
pub(crate) fn total_ac_ceiling_kw(asset_configs: &[Box<dyn Asset>]) -> f64 {
    asset_configs.iter().filter_map(|c| c.ac_ceiling_kw()).sum()
}

/// The share of the site's generation limit an asset takes (W5b, design E4): its AC ceiling
/// over all arrays' together, so the arrays' limits add up to the site's. 1 when no array
/// declares a ceiling (a lone array takes the whole limit, as before).
pub(crate) fn generation_limit_share(asset: &dyn Asset, total_ac_ceiling_kw: f64) -> f64 {
    match asset.ac_ceiling_kw() {
        Some(ac_kw) if total_ac_ceiling_kw > 0.0 => ac_kw / total_ac_ceiling_kw,
        _ => 1.0,
    }
}

impl SimState {
    /// Look up an asset entry by id (immutable). Test-only: production code finds an asset by
    /// what it declares, not by a fixed id.
    #[cfg(test)]
    pub fn asset(&self, id: &str) -> Option<&AssetEntry> {
        self.assets.iter().find(|a| a.id == id)
    }

    /// Look up an asset entry by id (mutable). Test-only: production code mutates an asset
    /// through the `Asset` trait (`find_asset_mut`) or the roster port.
    #[cfg(test)]
    pub fn asset_mut(&mut self, id: &str) -> Option<&mut AssetEntry> {
        self.assets.iter_mut().find(|a| a.id == id)
    }

    /// Look up entry + config by id (immutable).
    pub fn find_asset(&self, id: &str) -> Option<(&AssetEntry, &dyn Asset)> {
        self.assets
            .iter()
            .zip(self.asset_configs.iter())
            .find(|(e, _)| e.id == id)
            .map(|(e, c)| (e, c.as_ref()))
    }

    /// Look up entry + config by id (mutable). Uses index to satisfy borrow checker.
    pub fn find_asset_mut(&mut self, id: &str) -> Option<(&mut AssetEntry, &mut dyn Asset)> {
        let idx = self.assets.iter().position(|a| a.id == id)?;
        Some((&mut self.assets[idx], self.asset_configs[idx].as_mut()))
    }

    /// Iterator over (entry, config) pairs — parallel by index.
    pub fn iter_assets(&self) -> impl Iterator<Item = (&AssetEntry, &dyn Asset)> {
        self.assets
            .iter()
            .zip(self.asset_configs.iter().map(|c| c.as_ref()))
    }

    /// Add a new asset at runtime. Unlike the boot-fixed roster built by
    /// `from_params` (Battery/EvCharger/Heater/PvInverter/BaseLoad never grow
    /// or shrink), shiftable loads are added/removed while the sim is running
    /// (`shiftable-load-as-asset` design.md D3). Rejects a duplicate
    /// `asset_id`, mirroring the pre-existing HEMS-level duplicate check.
    pub fn add_asset(&mut self, entry: AssetEntry, config: Box<dyn Asset>) -> Result<(), String> {
        if self.assets.iter().any(|a| a.id == entry.id) {
            return Err(format!("duplicate asset_id: {}", entry.id));
        }
        self.assets.push(entry);
        self.asset_configs.push(config);
        Ok(())
    }

    /// Add a shiftable load at acceptance time (`shiftable-load-as-asset` design.md D1): it
    /// enters the roster not-yet-started, visible to forecasting and the MILP for its whole
    /// life. The one place a shiftable load becomes a roster entry.
    pub fn add_shiftable(&mut self, id: &str, load: ShiftableLoadAsset) -> Result<(), String> {
        let state = AssetState::ShiftableLoad(ShiftableLoadAsset::initial_state());
        self.add_asset(AssetEntry::new(id.to_string(), state, 0.0), Box::new(load))
    }

    /// Remove an asset by id. No-op (returns `false`) if not present.
    pub fn remove_asset(&mut self, id: &str) -> bool {
        let Some(idx) = self.assets.iter().position(|a| a.id == id) else {
            return false;
        };
        self.assets.remove(idx);
        self.asset_configs.remove(idx);
        true
    }

    /// Initialize from domain asset parameters.
    pub fn from_params(params: &[AssetParams], now: DateTime<Utc>) -> Self {
        Self::from_params_seeded(params, now, StdRng::from_entropy())
    }
    /// Like `from_params`, but with an explicit RNG for deterministic tests (R-24).
    pub fn from_params_seeded(params: &[AssetParams], now: DateTime<Utc>, rng: StdRng) -> Self {
        let mut configs: Vec<Box<dyn Asset>> = Vec::new();
        let mut entries: Vec<AssetEntry> = Vec::new();

        for ap in params {
            let (id, cfg, state) = asset_config_and_state_from_params(ap);
            let setpoint_kw = cfg.default_setpoint();
            entries.push(AssetEntry::new(id, state, setpoint_kw));
            configs.push(cfg);
        }

        Self {
            asset_configs: configs,
            assets: entries,
            grid: GridMeter::default(),
            grid_asset: Grid::new(),
            pv_smoothing: PvSmoothingState::default(),
            base_load_smoothing: HashMap::new(),
            rng,
            last_tick: now,
        }
    }

    /// Run one simulation tick.
    ///
    /// Inject parameters implement Behaviour B (pv_irradiance + EMA smoothing) and
    /// Behaviour C (frozen env/state while active, snap-back on release):
    /// - `pv_irradiance_override`: if Some, freeze PV irradiance; if None and was active,
    ///   decay back to the natural model with time constant `pv_tau_s` (seconds;
    ///   default `≈2847.4s`, `pv-competence-consolidation` D7).
    /// - `ambient_temp_c_override`: if Some, override heater ambient temp; else use 10.0°C.
    /// - `base_load_kw_override`: if Some, one-shot: captures offset then cleared by sim loop.
    /// - `base_load_alpha`: EMA factor for base load blend-back (0.0–1.0; default 0.1).
    /// - `ev_plugged_override`: if Some, hold EV plugged state; else let physics drive it.
    /// - `weather_pv_kw`: weather-sourced actual PV power (kW, generation-positive), via
    ///   `entities::solar::resolve_weather_pv_kw` (R-50). A forced `pv_irradiance_override`
    ///   (the tick it's posted) wins outright, weather ignored; otherwise weather (if
    ///   configured/fresh) is the base with any decaying override offset blended
    ///   additively on top; sin model only when no weather is configured at all.
    /// - `heater_emergency_by_asset`: Behaviour C per heater, see `Heater::apply_tick_overrides`.
    /// - `ev_departure_by_asset`: the governing session's departure per EV.
    /// - `pv_measured_kw`/`base_load_measured_kw`: real-measurement MQTT feeds;
    ///   PV outranks `weather_pv_kw`, BaseLoad replaces the natural profile+noise base.
    /// - `weather_pv_forecast`: the full weather-forecast series behind `weather_pv_kw`
    ///   (`pv-competence-consolidation`) — threaded onto `PvInverter` each tick so
    ///   `max_effort_schedule` can answer for points beyond `now` without a
    ///   site-level caller supplying weather data directly.
    /// - `base_load_heuristic_kw`: BL-40's 3rd fallback tier — the site's learned
    ///   base-load heuristic (`AssetHeuristics::sample_kw`), used for `natural_base_kw`
    ///   only when `base_load_measured_kw` is absent; the synthetic spike model
    ///   remains the true last resort when neither is available.
    ///
    /// See `peek_pv_kw` (`pv_preview.rs`) for a read-only preview of this tick's PV term.
    pub fn tick(&mut self, inputs: TickInputs) {
        // Destructured rather than read through `inputs.` so the body below
        // is unchanged from when these were 25 positional parameters.
        let TickInputs {
            dt_s,
            now,
            setpoints,
            pv_irradiance_override,
            pv_tau_s,
            pv_generation_limit_override,
            pv_curtailment_source,
            ambient_temp_c_override,
            heater_temp_min_override,
            heater_temp_max_override,
            heater_target_c_override,
            heater_emergency_by_asset,
            base_load_kw_override,
            base_load_alpha,
            ev_plugged_override,
            ev_soc_target_override,
            ev_departure_by_asset,
            request_targets,
            feeds,
        } = inputs;
        let natural_irradiance = crate::entities::solar::natural_irradiance_at(now);

        // Behaviour B — PV perturbation overlay.
        let irradiance =
            self.pv_smoothing
                .update(pv_irradiance_override, natural_irradiance, dt_s, pv_tau_s);

        // The site's generation limit is shared over the arrays by their AC ceilings.
        let total_ac_ceiling_kw = total_ac_ceiling_kw(&self.asset_configs);

        // Bundles this tick's override inputs for `TickOverridable`
        // (design.md Decision D5) — pre-resolved where resolution needs
        // cross-asset state (`pv_irradiance`/`pv_irradiance_offset`,
        // `base_load_baseline_kw`, both resolved above), so each asset's
        // `apply_tick_overrides` only assigns fields, never recomputes
        // smoothing. Built once, shared read-only by every asset in the loop
        // below (Battery declines — no arm in the old match for it either).
        let mut tick_overrides = TickOverrides {
            now,
            pv_irradiance: irradiance,
            pv_irradiance_offset: self.pv_smoothing.irradiance_offset,
            pv_tau_s,
            pv_generation_limit_kw: None,
            pv_curtailment_source,
            // Weather is never nulled by a manual override anymore — a
            // recently-released override's decaying irradiance_offset blends
            // additively on top of it instead (see `PvInverter::step_inner`).
            // Only a forced override (this exact tick) takes exclusive control.
            pv_weather_power_kw: None,
            pv_weather_forecast: None,
            pv_measured_power_kw: None,
            pv_irradiance_forced: pv_irradiance_override.is_some(),
            heater_ambient_temp_c_override: ambient_temp_c_override,
            heater_temp_min_override,
            heater_temp_max_override,
            heater_emergency_curtail_override: None,
            heater_emergency_absorb_override: None,
            base_load_measured_kw: None,
            base_load_baseline_kw: None,
            base_load_heuristic: None,
            base_load_received: None,
            ev_plugged_override,
            ev_soc_target_override,
            ev_departure_time: None,
            heater_request_ceiling_c: None,
        };

        let dt = chrono::Duration::milliseconds((dt_s * 1000.0) as i64);
        let mut total_kw = 0.0;

        for (cfg, entry) in self.asset_configs.iter_mut().zip(self.assets.iter_mut()) {
            // ── Apply environment and Behaviour C state injections ────────
            // The per-asset part: this asset's own emergency mode and departure.
            let (curtail, absorb) = heater_emergency_by_asset
                .get(&entry.id)
                .copied()
                .unwrap_or((None, None));
            tick_overrides.heater_emergency_curtail_override = curtail;
            tick_overrides.heater_emergency_absorb_override = absorb;
            tick_overrides.ev_departure_time = ev_departure_by_asset.get(&entry.id).copied();
            // A request's target (opportunistic objective only); the sim inject still wins.
            tick_overrides.ev_soc_target_override = ev_soc_target_override.or_else(|| {
                (request_targets.ev_soc_target_frac_by_asset)
                    .get(&entry.id)
                    .copied()
            });
            // The sim's comfort target wins over a request's, as the other sim injects do.
            tick_overrides.heater_request_ceiling_c = heater_target_c_override.or_else(|| {
                (request_targets.heater_ceiling_c_by_asset)
                    .get(&entry.id)
                    .copied()
            });
            // Its own feeds (W5b): an array's weather and generation-limit share, a measured
            // asset's reading, a base load's heuristic and its own Behaviour B baseline.
            let id = entry.id.as_str();
            let measured_kw = feeds.measured_kw.get(id).copied();
            tick_overrides.pv_weather_power_kw = feeds.weather_pv_kw.get(id).copied();
            tick_overrides.pv_weather_forecast = feeds.weather_pv_forecast.get(id).cloned();
            tick_overrides.pv_measured_power_kw = measured_kw;
            tick_overrides.pv_generation_limit_kw = pv_generation_limit_override.map(|limit_kw| {
                limit_kw * generation_limit_share(cfg.as_ref(), total_ac_ceiling_kw)
            });
            tick_overrides.base_load_measured_kw = measured_kw;
            tick_overrides.base_load_heuristic = feeds.heuristic.get(id).cloned();
            tick_overrides.base_load_received = feeds.base_load_received.get(id).cloned();
            tick_overrides.base_load_baseline_kw =
                cfg.as_any().downcast_ref::<BaseLoad>().map(|bl| {
                    let natural_base_kw =
                        bl.natural_base_kw(measured_kw, feeds.heuristic_kw(id, now), now);
                    self.base_load_smoothing
                        .entry(entry.id.clone())
                        .or_default()
                        .update(
                            base_load_kw_override,
                            natural_base_kw,
                            dt_s,
                            base_load_alpha,
                        )
                });
            if let Some(overridable) = cfg.as_tick_overridable() {
                overridable.apply_tick_overrides(&mut entry.state, &tick_overrides);
            }

            // ── Dispatch physics ──────────────────────────────────────────
            let sp = setpoints
                .get(&entry.id)
                .copied()
                .unwrap_or_else(|| cfg.default_setpoint());
            let (new_state, actual_kw) = cfg.step(&entry.state, sp, dt);
            entry.state = new_state;
            entry.last_power_kw = actual_kw;
            entry.setpoint_kw = sp;
            entry.energy.integrate(actual_kw, dt_s);
            total_kw += actual_kw;
        }

        self.derive_grid_meter(total_kw, now, dt_s);

        // Drop any asset reporting itself finished this tick (design.md D3a
        // of shiftable-load-as-asset — currently only `ShiftableLoadAsset`).
        // A separate pass, not interleaved with the loop above: removal
        // shifts indices of the parallel `assets`/`asset_configs` vectors.
        let finished_ids: Vec<String> = self
            .assets
            .iter()
            .zip(self.asset_configs.iter())
            .filter(|(entry, cfg)| cfg.is_removable(&entry.state))
            .map(|(entry, _)| entry.id.clone())
            .collect();
        for id in finished_ids {
            self.remove_asset(&id);
        }
    }
}

// `to_sensor_snapshot`/`to_sim_snapshot`/`to_timeline_snapshot` live in
// `snapshot.rs` to keep this file under the file-size cap.

/// Convert domain asset parameters into (asset_id, boxed Asset, initial AssetState).
fn asset_config_and_state_from_params(ap: &AssetParams) -> (String, Box<dyn Asset>, AssetState) {
    match ap {
        AssetParams::Battery(c) => (
            c.id.clone(),
            Box::new(Battery::from_params(c)),
            AssetState::Battery(Battery::initial_state(c)),
        ),
        AssetParams::Ev(c) => (
            c.id.clone(),
            Box::new(EvCharger::from_params(c)),
            AssetState::Ev(EvCharger::initial_state(c)),
        ),
        AssetParams::Heater(c) => (
            c.id.clone(),
            Box::new(Heater::from_params(c)),
            AssetState::Heater(Heater::initial_state(c)),
        ),
        AssetParams::Pv(c) => (
            c.id.clone(),
            Box::new(PvInverter::from_params(c)),
            AssetState::Pv(PvInverter::initial_state(c)),
        ),
        AssetParams::BaseLoad(c) => (
            c.id.clone(),
            Box::new(BaseLoad::from_params(c)),
            AssetState::BaseLoad(BaseLoad::initial_state(c)),
        ),
    }
}

/// Build the sim control schema from domain asset params — no mutex required.
///
/// The schema is static: it depends only on startup configuration, not on runtime
/// simulator state. This allows `GET /sim/schema` to respond without blocking
/// on the sim mutex during MILP solving.
pub fn schema_from_params(
    params: &[AssetParams],
) -> HashMap<String, Vec<crate::assets::ControlDescriptor>> {
    let mut out = HashMap::new();
    for ap in params {
        let (id, cfg, _) = asset_config_and_state_from_params(ap);
        out.insert(id, cfg.control_schema());
    }
    out
}

fn default_history_buffer() -> AssetHistoryBuffer {
    AssetHistoryBuffer::new(3600)
}

#[cfg(test)]
mod tests;
