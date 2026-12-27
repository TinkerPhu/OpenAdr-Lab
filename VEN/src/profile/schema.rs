use crate::entities::asset_params::{
    AssetParams, BaseLoadParams, BatteryParams, EvParams, EvUsageDayParams, EvUsageMode,
    EvUsageSimParams, HeaterParams, PvForecastParams, PvParams,
};
use crate::profile::weather_pv::WeatherPvConfig;
use serde::Deserialize;

/// The `planner:` block lives in `profile::planner` (moved there to keep this
/// file under the production-line cap); re-exported so existing
/// `profile::schema::PlannerConfig` paths keep resolving.
pub use super::planner::PlannerConfig;

/// YAML-loaded asset profile tagged enum for the `assets:` list format.
/// Each entry has a `type` discriminator plus type-specific fields.
/// Renamed from `AssetConfig` in Phase A to avoid collision with `assets::AssetConfig`
/// (runtime physics dispatch enum).
#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum AssetProfile {
    /// Boxed: an EV entry carries two usage patterns besides its params, more than twice the size of
    /// any other entry.
    Ev(Box<EvConfig>),
    Heater(HeaterConfig),
    Pv(PvConfig),
    Battery(BatteryParams),
    BaseLoad(BaseLoadConfig),
}

impl AssetProfile {
    /// This entry's domain-level `AssetParams`: the params it read, with what the profile states
    /// only indirectly resolved (`*Config::to_params`). Called at startup only.
    pub fn to_params(&self) -> AssetParams {
        match self {
            AssetProfile::Battery(p) => AssetParams::Battery(p.clone()),
            AssetProfile::Ev(c) => AssetParams::Ev(c.to_params()),
            AssetProfile::Heater(c) => AssetParams::Heater(c.to_params()),
            AssetProfile::Pv(c) => AssetParams::Pv(c.to_params()),
            AssetProfile::BaseLoad(c) => AssetParams::BaseLoad(c.params.clone()),
        }
    }
}

impl Profile {
    /// Convert all asset profiles to domain `AssetParams` (one allocation at startup).
    pub fn asset_params(&self) -> Vec<AssetParams> {
        self.assets.iter().map(|ap| ap.to_params()).collect()
    }
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct Profile {
    /// New typed asset list format.
    #[serde(default)]
    pub assets: Vec<AssetProfile>,
    #[serde(default)]
    pub simulator: SimulatorConfig,
    #[serde(default)]
    pub planner: PlannerConfig,
    #[serde(default)]
    pub grid: super::grid::GridConfig,
    #[serde(default)]
    pub history: HistoryConfig,
    /// Retired site-level sections (W5b): the weather geometry is each PV asset's own
    /// `weather:` block, the measurement switch each PV / base-load asset's own
    /// `measurement:`. Read only so validation can name the new place.
    #[serde(default)]
    pub weather_pv: Option<serde_yaml::Value>,
    #[serde(default)]
    pub measurements: Option<serde_yaml::Value>,
    /// GB-09: per-VEN VTN poll cadence + startup jitter. Omitted -> 30/30/60s, zero-jitter defaults.
    #[serde(default)]
    pub polling: super::polling::PollConfig,
    /// R-59: VTN-communication-loss power curtailment. Optional and
    /// additive — absent by default, so every profile without it parses and
    /// behaves exactly as before this section existed.
    #[serde(default)]
    pub comms_loss: Option<super::comms_loss::CommsLossConfig>,
    /// Base-load heuristics learner tuning (window/half-life/shrinkage/
    /// cold-start gate). Omitted -> today's tuned defaults.
    #[serde(default)]
    pub heuristics: super::heuristics::HeuristicsConfig,
}

impl Profile {
    /// Each PV array's weather-forecast params, by asset id: the arrays whose profile entry
    /// has a `weather:` block. Empty when none has — callers (the `GET /weather` route)
    /// treat that as "derived state unavailable," not an error.
    pub fn pv_weather_params(&self) -> std::collections::BTreeMap<String, PvForecastParams> {
        self.assets
            .iter()
            .filter_map(|a| match a {
                AssetProfile::Pv(pv) => {
                    Some((pv.params.id.clone(), pv.weather.as_ref()?.to_params()))
                }
                _ => None,
            })
            .collect()
    }

    /// Base-load heuristics learner config, resolved from the profile's
    /// `heuristics:` section (or its defaults if omitted).
    pub fn heuristics_config(&self) -> crate::services::heuristics::HeuristicsConfig {
        self.heuristics.to_config()
    }

    /// Each PV array's model card (version, constants, defaulted names), by asset id: the arrays with a
    /// `weather:` block, as `pv_weather_params`.
    pub fn pv_model_cards(
        &self,
    ) -> std::collections::BTreeMap<String, lab_forecast::pv_profile::PvModelCard> {
        self.assets
            .iter()
            .filter_map(|a| match a {
                AssetProfile::Pv(pv) => {
                    Some((pv.params.id.clone(), pv.weather.as_ref()?.model_card()))
                }
                _ => None,
            })
            .collect()
    }

    /// Which asset each external feed belongs to (`AssetFeedConfig`).
    pub fn asset_feeds(&self) -> crate::entities::asset_params::AssetFeedConfig {
        crate::entities::asset_params::AssetFeedConfig {
            pv_weather: self.pv_weather_params(),
            pv_model_cards: self.pv_model_cards(),
            measured_pv: self.measured_pv_asset(),
            measured_base_load: self.measured_base_load_asset(),
        }
    }

    /// The PV asset whose real measured reading this VEN trusts: the one whose
    /// `measurement.enabled` is set (the profile-level half of the two-gate design; the other
    /// half is the `PV_MEASUREMENT_MQTT_HOST` env var). `None` when none is.
    pub fn measured_pv_asset(&self) -> Option<String> {
        self.assets.iter().find_map(|a| match a {
            AssetProfile::Pv(pv) if pv.measurement.enabled => Some(pv.params.id.clone()),
            _ => None,
        })
    }

    /// The base-load asset whose real measured reading this VEN trusts. Same two-gate
    /// design as `measured_pv_asset`.
    pub fn measured_base_load_asset(&self) -> Option<String> {
        self.assets.iter().find_map(|a| match a {
            AssetProfile::BaseLoad(b) if b.measurement.enabled => Some(b.params.id.clone()),
            _ => None,
        })
    }
}

pub use lab_forecast::pv_profile::MeasurementSwitch;

/// WP1.2/WP1.3 (Phase 1, A-1) — persistent history sampling + retention.
#[derive(Debug, Clone, Deserialize)]
pub struct HistoryConfig {
    #[serde(default = "super::defaults::default_history_enabled")]
    pub enabled: bool,
    #[serde(default = "super::defaults::default_history_retention_days")]
    pub retention_days: u32,
}

impl Default for HistoryConfig {
    fn default() -> Self {
        Self {
            enabled: super::defaults::default_history_enabled(),
            retention_days: super::defaults::default_history_retention_days(),
        }
    }
}

/// An `ev` entry: the EV's params, plus the two usage keys a profile states instead of one
/// mode-tagged `EvParams::usage_sim` (R-159).
#[derive(Debug, Clone, Deserialize)]
pub struct EvConfig {
    /// Simulated daily leave/return usage pattern (`ev-usage-simulation`).
    /// `None` (the default) means this EV never leaves — today's behavior,
    /// unchanged. Mutually exclusive with `usage_forecast`.
    #[serde(default)]
    pub usage_sim: Option<EvUsageSimConfig>,
    /// Same daily leave/return pattern as `usage_sim`, but the schedule is also
    /// disclosed to the planner as per-slot availability (`ev-usage-forecast`),
    /// instead of the planner only finding out once the EV has actually left.
    /// Same config shape — the two differ only in planner disclosure, so they
    /// share one type. Mutually exclusive with `usage_sim`.
    #[serde(default)]
    pub usage_forecast: Option<EvUsageSimConfig>,
    /// Every other key of the entry, at the same level of the YAML.
    #[serde(flatten)]
    pub params: EvParams,
}

impl EvConfig {
    /// The EV's params with its usage pattern. The two YAML keys are mutually exclusive
    /// (enforced in `validate`), so they collapse into one mode-tagged value here.
    pub fn to_params(&self) -> EvParams {
        let usage_sim = self
            .usage_sim
            .as_ref()
            .map(|u| (EvUsageMode::Simulated, u))
            .or_else(|| {
                self.usage_forecast
                    .as_ref()
                    .map(|u| (EvUsageMode::Forecast, u))
            })
            .map(|(mode, u)| EvUsageSimParams {
                mode,
                engage_charge_planning: u.engage_charge_planning,
                weekday: u.weekday.clone(),
                weekend: u.weekend.clone(),
                min_soc_after_drop_pct: u.min_soc_after_drop_pct,
            });
        EvParams {
            usage_sim,
            ..self.params.clone()
        }
    }
}

/// A profile-configured, opt-in daily leave/return usage pattern for an EV
/// (`ev-usage-simulation`). Absent by default; every EV without this section
/// stays plugged in for the whole run, exactly as before this feature existed.
#[derive(Debug, Clone, Deserialize)]
pub struct EvUsageSimConfig {
    /// If true, the EV's next simulated leave instant is offered to the
    /// planner in advance (as a simulated-origin charge session) once it
    /// falls within the planner's horizon. If false, the planner only reacts
    /// once the EV actually unplugs, exactly like an unannounced departure.
    #[serde(default)]
    pub engage_charge_planning: bool,
    pub weekday: EvUsageDayParams,
    pub weekend: EvUsageDayParams,
    /// Floor for the state-of-charge drop applied at return (%, 0-100). SoC
    /// never drops below this after a trip.
    #[serde(default = "super::defaults::default_ev_usage_sim_min_soc_after_drop_pct")]
    pub min_soc_after_drop_pct: f64,
}

/// A `heater` entry: the heater's params, plus the keys from which two of them are derived
/// (R-159).
#[derive(Debug, Clone, Deserialize)]
pub struct HeaterConfig {
    /// True hard safety ceiling (°C), above `temp_max_c` — e.g. scalding risk / relief-valve
    /// limit for a hot-water tank. Only reachable in `HeaterEmergencyMode::Absorb`, which is
    /// not wired to a live VTN signal yet (sim-inject only). Defaults to `temp_max_c` (no
    /// extra headroom) when omitted, so existing profiles are unaffected.
    #[serde(default)]
    pub temp_safety_max_c: Option<f64>,
    /// Tank volume in litres. If set, thermal mass = `volume_l × 4.186 / 3600` kWh/°C.
    /// Takes precedence over `thermal_mass_kwh_per_c`. For a 200 L water tank: ~0.233 kWh/°C.
    #[serde(default)]
    pub volume_l: Option<f64>,
    /// Explicit thermal mass (kWh/°C). Used when `volume_l` is not set; without either, the
    /// default of `HeaterParams` (the legacy space-heater value).
    #[serde(default)]
    pub thermal_mass_kwh_per_c: Option<f64>,
    /// Every other key of the entry, at the same level of the YAML.
    #[serde(flatten)]
    pub params: HeaterParams,
}

impl HeaterConfig {
    /// Effective thermal mass (kWh/°C): `volume_l`, else `thermal_mass_kwh_per_c`, else the
    /// default.
    pub fn effective_thermal_mass(&self) -> f64 {
        match (self.volume_l, self.thermal_mass_kwh_per_c) {
            (Some(volume_l), _) => volume_l * 4.186 / 3600.0,
            (None, Some(mass)) => mass,
            (None, None) => HeaterParams::default().thermal_mass_kwh_per_c,
        }
    }

    /// The heater's params with its thermal mass and safety ceiling resolved.
    pub fn to_params(&self) -> HeaterParams {
        HeaterParams {
            temp_safety_max_c: self.temp_safety_max_c.unwrap_or(self.params.temp_max_c),
            thermal_mass_kwh_per_c: self.effective_thermal_mass(),
            ..self.params.clone()
        }
    }
}

/// A `pv` entry: the array's params, plus its inverter rating (defaulting to the array's), its
/// weather block and its measurement switch (R-159).
#[derive(Debug, Clone, Deserialize)]
pub struct PvConfig {
    /// Inverter's true AC output capability (kW), distinct from `rated_kw` (installed DC panel
    /// peak) — real installations routinely run an inverter rated below panel peak (deliberate
    /// DC/AC oversizing). Defaults to `rated_kw` when omitted, so existing profiles are unaffected.
    #[serde(default)]
    pub inverter_max_kw: Option<f64>,
    /// This array's weather-forecast geometry and rating (weather-forecast-visibility). An
    /// array without one follows its own irradiance model.
    #[serde(default)]
    pub weather: Option<WeatherPvConfig>,
    #[serde(default)]
    pub measurement: MeasurementSwitch,
    /// Every other key of the entry, at the same level of the YAML.
    #[serde(flatten)]
    pub params: PvParams,
}

impl PvConfig {
    /// The array's params with its inverter rating resolved.
    pub fn to_params(&self) -> PvParams {
        PvParams {
            inverter_max_kw: self.inverter_max_kw.unwrap_or(self.params.rated_kw),
            ..self.params.clone()
        }
    }
}

/// A `base_load` entry: the base load's params, plus its measurement switch (R-159).
#[derive(Debug, Clone, Deserialize)]
pub struct BaseLoadConfig {
    #[serde(default)]
    pub measurement: MeasurementSwitch,
    /// Every other key of the entry, at the same level of the YAML.
    #[serde(flatten)]
    pub params: BaseLoadParams,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SimulatorConfig {
    #[serde(default = "super::defaults::default_tick")]
    pub tick_s: u64,
    #[serde(default = "super::defaults::default_persist_every")]
    pub persist_every_s: u64,
}

#[cfg(test)]
#[path = "tests/asset_profile_tests.rs"]
mod asset_profile_tests;
