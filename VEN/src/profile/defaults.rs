use super::grid::GridConfig;
use super::heuristics::HeuristicsConfig;
use super::polling::PollConfig;
use super::schema::{HeaterConfig, SimulatorConfig};

pub(super) fn default_asset_id_ev() -> String {
    crate::ids::ASSET_EV.to_string()
}

pub(super) fn default_ev_max_charge() -> f64 {
    7.4
}
pub(super) fn default_ev_max_discharge() -> f64 {
    0.0
}
pub(super) fn default_ev_soc() -> f64 {
    0.5
}
pub(super) fn default_ev_battery() -> f64 {
    60.0
}
pub(super) fn default_ev_soc_target() -> f64 {
    0.8
}
pub(super) fn default_ev_min_charge() -> f64 {
    1.4
}
pub(super) fn default_ev_response_delay() -> f64 {
    10.0
}
pub(super) fn default_ev_v2g_capable() -> bool {
    false
}

pub(super) fn default_ev_usage_sim_jitter_min() -> f64 {
    15.0
}
pub(super) fn default_ev_usage_sim_leave_probability() -> f64 {
    1.0
}
pub(super) fn default_ev_usage_sim_soc_drop_stddev_pct() -> f64 {
    2.0
}
pub(super) fn default_ev_usage_sim_min_soc_after_drop_pct() -> f64 {
    5.0
}

pub(super) fn default_history_enabled() -> bool {
    true
}
pub(super) fn default_history_retention_days() -> u32 {
    90
}

/// R-59: market-practice default (grid-code style comms-loss curtailment).
/// A mid-size EV's real-world consumption [kWh/km].
pub(super) fn default_ev_consumption_kwh_per_km() -> f64 {
    0.18
}
pub(super) fn default_comms_loss_max_power_pct() -> f64 {
    0.7
}
/// R-59: several consecutive failed VTN polls (backoff already absorbs
/// transient blips) before curtailment engages.
pub(super) fn default_comms_loss_debounce_s() -> u64 {
    60
}

impl HeaterConfig {
    /// Effective thermal mass (kWh/°C).
    /// Priority: `volume_l` → `thermal_mass_kwh_per_c` → 2.0 (legacy default).
    pub fn effective_thermal_mass(&self) -> f64 {
        if let Some(v) = self.volume_l {
            v * 4.186 / 3600.0
        } else {
            self.thermal_mass_kwh_per_c.unwrap_or(2.0)
        }
    }

    /// Effective Newton cooling coefficient (kW/°C).
    pub fn effective_k_loss(&self) -> f64 {
        self.k_loss_kw_per_c.unwrap_or(0.1)
    }

    /// Effective constant hot water draw (kW thermal).
    pub fn effective_draw_kw(&self) -> f64 {
        self.draw_kw.unwrap_or(0.0)
    }

    /// Relay switching penalty coefficient [EUR/switch event] for the MILP objective.
    pub fn effective_switching_penalty(&self) -> f64 {
        self.switching_penalty_eur.unwrap_or(0.01)
    }
}

pub(super) fn default_asset_id_heater() -> String {
    crate::ids::ASSET_HEATER.to_string()
}

pub(super) fn default_heater_max() -> f64 {
    5.0
}
pub(super) fn default_heater_temp() -> f64 {
    20.0
}
pub(super) fn default_heater_min() -> f64 {
    18.0
}
pub(super) fn default_heater_max_temp() -> f64 {
    23.0
}

/// Thermostat deadband, both ends of the band. 3.0 °C is what the floor's
/// hard-coded `EMERGENCY_HYSTERESIS_C` used before it became configurable, so
/// this default reproduces the previous behaviour exactly.
pub(super) fn default_thermostat_delta_c() -> f64 {
    3.0
}

pub(super) fn default_asset_id_pv() -> String {
    crate::ids::ASSET_PV.to_string()
}
pub(super) fn default_pv_rated() -> f64 {
    5.0
}
pub(super) fn default_pv_co2_g_kwh() -> f64 {
    crate::entities::asset_params::DEFAULT_PV_CO2_G_KWH
}

pub(super) fn default_asset_id_battery() -> String {
    crate::ids::ASSET_BATTERY.to_string()
}

pub(super) fn default_battery_capacity() -> f64 {
    10.0
}
pub(super) fn default_battery_charge() -> f64 {
    5.0
}
pub(super) fn default_battery_discharge() -> f64 {
    5.0
}
pub(super) fn default_battery_soc() -> f64 {
    0.5
}
pub(super) fn default_battery_efficiency() -> f64 {
    0.92
}
pub(super) fn default_battery_min_soc() -> f64 {
    0.10
}

pub(super) fn default_asset_id_base_load() -> String {
    crate::ids::ASSET_BASE_LOAD.to_string()
}
pub(super) fn default_base_load_kw() -> f64 {
    0.5
}

pub(super) fn default_spike_jitter_h() -> f64 {
    0.25
}
pub(super) fn default_spike_duration_h() -> f64 {
    0.5
}
pub(super) fn default_spike_ramp_h() -> f64 {
    0.05
}
pub(super) fn default_spike_probability() -> f64 {
    1.0
}

impl Default for SimulatorConfig {
    fn default() -> Self {
        Self {
            tick_s: default_tick(),
            persist_every_s: default_persist_every(),
        }
    }
}

pub(super) fn default_tick() -> u64 {
    1
}
pub(super) fn default_persist_every() -> u64 {
    15
}

pub(super) fn default_max_import_kw() -> f64 {
    25.0
}
pub(super) fn default_max_export_kw() -> f64 {
    10.0
}

impl Default for GridConfig {
    fn default() -> Self {
        Self {
            max_import_kw: default_max_import_kw(),
            max_export_kw: default_max_export_kw(),
        }
    }
}

// Each delegates to the single canonical `services::heuristics::HeuristicsConfig::default()`
// so the numeric literals live in exactly one place, not duplicated across
// the profile-layer and runtime defaulting mechanisms.
pub(super) fn default_heuristics_rolling_window_days() -> u32 {
    crate::services::heuristics::HeuristicsConfig::default().rolling_window_days
}
pub(super) fn default_heuristics_ewma_halflife_days() -> f64 {
    crate::services::heuristics::HeuristicsConfig::default().ewma_halflife_days
}
pub(super) fn default_heuristics_shrinkage_k_days() -> f64 {
    crate::services::heuristics::HeuristicsConfig::default().shrinkage_k_days
}
pub(super) fn default_heuristics_min_samples_for_confidence() -> usize {
    crate::services::heuristics::HeuristicsConfig::default().min_samples_for_confidence
}

impl Default for HeuristicsConfig {
    fn default() -> Self {
        Self {
            rolling_window_days: default_heuristics_rolling_window_days(),
            ewma_halflife_days: default_heuristics_ewma_halflife_days(),
            shrinkage_k_days: default_heuristics_shrinkage_k_days(),
            min_samples_for_confidence: default_heuristics_min_samples_for_confidence(),
        }
    }
}

pub(super) fn default_poll_events_secs() -> u64 {
    30
}
pub(super) fn default_poll_programs_secs() -> u64 {
    30
}
pub(super) fn default_poll_reports_secs() -> u64 {
    60
}

impl Default for PollConfig {
    fn default() -> Self {
        Self {
            events_secs: default_poll_events_secs(),
            programs_secs: default_poll_programs_secs(),
            reports_secs: default_poll_reports_secs(),
            startup_jitter_fixed_pct: 0.0,
            startup_jitter_random_max_pct: 0.0,
        }
    }
}

pub(super) fn default_power_stages() -> u8 {
    2
}
