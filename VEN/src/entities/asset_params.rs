use serde::{Deserialize, Serialize};
use ts_rs::TS;

// ── Battery ─────────────────────────────────────────────────────────────────

/// Read straight from the profile's `assets:` entry (R-159): every key a profile omits takes
/// `Default` below, the one place the defaults are written.
#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct BatteryParams {
    pub id: String,
    pub capacity_kwh: f64,
    pub max_charge_kw: f64,
    pub max_discharge_kw: f64,
    #[serde(rename = "initial_soc")]
    pub initial_soc_frac: f64,
    pub round_trip_efficiency: f64,
    #[serde(rename = "min_soc")]
    pub min_soc_frac: f64,
    /// Override for auto-computed terminal energy reward [EUR/kWh].
    /// None → auto-compute from avg import tariff × round_trip_efficiency.
    /// Some(0.0) → disabled. Some(x) → fixed at x EUR/kWh.
    pub c_terminal_eur_kwh: Option<f64>,
}

impl Default for BatteryParams {
    fn default() -> Self {
        Self {
            id: crate::ids::ASSET_BATTERY.to_string(),
            capacity_kwh: 10.0,
            max_charge_kw: 5.0,
            max_discharge_kw: 5.0,
            initial_soc_frac: 0.5,
            round_trip_efficiency: 0.92,
            min_soc_frac: 0.10,
            c_terminal_eur_kwh: None,
        }
    }
}

// ── EV ───────────────────────────────────────────────────────────────────────

/// Read straight from the profile's `assets:` entry (R-159, through `profile::schema::EvConfig`): every key a profile omits takes
/// `Default` below, the one place the defaults are written.
#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct EvParams {
    pub id: String,
    pub max_charge_kw: f64,
    pub max_discharge_kw: f64,
    #[serde(rename = "initial_soc")]
    pub initial_soc_frac: f64,
    pub battery_kwh: f64,
    #[serde(rename = "soc_target")]
    pub soc_target_frac: f64,
    pub default_charge_kw: f64,
    /// Minimum charge power when plugged in (kW). EVSE semi-continuous lower bound: if charging
    /// at all, power must be at least this value (no trickle charging). Typical EVSE minimum:
    /// 6 A × 230 V ≈ 1.4 kW.
    pub min_charge_kw: f64,
    /// BL-12: expected controller response delay (s), simulated as a single-tick lag.
    pub response_delay_s: f64,
    /// Whether this EV's EVSE hardware actually supports bidirectional
    /// (vehicle-to-grid) discharge. False by default — `max_discharge_kw` is
    /// otherwise inert (see `EvCharger::from_params`).
    pub v2g_capable: bool,
    /// Energy this vehicle uses per kilometre driven [kWh/km].
    ///
    /// Converts a session's stated trip distance into the charge the trip will
    /// consume. Per-km rather than Europe's more familiar kWh/100 km because every
    /// call site wants the per-km figure and a stray factor of 100 is a bug waiting
    /// to happen; a UI may still present it per 100 km.
    pub consumption_kwh_per_km: f64,
    /// Simulated daily leave/return usage pattern (`ev-usage-simulation`).
    /// `None` means this EV never leaves — today's behavior, unchanged. Resolved by
    /// `EvConfig` from the profile's `usage_sim` / `usage_forecast` keys, not read here.
    #[serde(skip)]
    pub usage_sim: Option<EvUsageSimParams>,
}

impl Default for EvParams {
    fn default() -> Self {
        Self {
            id: crate::ids::ASSET_EV.to_string(),
            max_charge_kw: 7.4,
            max_discharge_kw: 0.0,
            initial_soc_frac: 0.5,
            battery_kwh: 60.0,
            soc_target_frac: 0.8,
            default_charge_kw: 0.0,
            min_charge_kw: 1.4,
            response_delay_s: 10.0,
            v2g_capable: false,
            // ~0.18 kWh/km is a mid-size EV's real-world figure; 40 km is a
            // typical day's driving. Both are profile-overridable.
            consumption_kwh_per_km: 0.18,
            usage_sim: None,
        }
    }
}

/// Whether the EV's daily usage schedule is only simulated physically, or also
/// disclosed to the planner as per-slot availability (`ev-usage-forecast`).
/// Both modes simulate the same physics; they differ only in what the planner
/// is told. One field rather than two `Option`s, so "both at once" is
/// structurally impossible below the YAML layer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum EvUsageMode {
    /// `usage_sim`: physics only. The planner learns nothing in advance (unless
    /// `engage_charge_planning` writes a session — see `usage_sim_plan_ahead`).
    Simulated,
    /// `usage_forecast`: physics, plus the schedule fed to the planner as
    /// truthful per-slot availability.
    Forecast,
}

/// A profile-configured, opt-in daily leave/return usage pattern for an EV
/// (`ev-usage-simulation`, `ev-usage-forecast`). See `assets::ev_schedule` for
/// the daily-trip generation this drives.
#[derive(Debug, Clone)]
pub struct EvUsageSimParams {
    /// Which of the two usage classes the profile declared.
    pub mode: EvUsageMode,
    /// If true, the EV's next simulated leave instant is offered to the
    /// planner in advance (as a simulated-origin charge session) once it
    /// falls within the planner's horizon.
    pub engage_charge_planning: bool,
    pub weekday: EvUsageDayParams,
    pub weekend: EvUsageDayParams,
    /// Floor for the state-of-charge drop applied at return (%, 0-100).
    pub min_soc_after_drop_pct: f64,
}

/// One day-type's (weekday or weekend) leave/return schedule, read straight from the profile's
/// `usage_sim` / `usage_forecast` block (R-159).
#[derive(Debug, Clone, Deserialize)]
pub struct EvUsageDayParams {
    /// Nominal instant the EV leaves, local-clock time of day.
    pub leave_time: chrono::NaiveTime,
    /// Uniform jitter applied to `leave_time`, in minutes (± this amount).
    #[serde(default = "usage_day_default::jitter_min")]
    pub leave_jitter_min: f64,
    /// Nominal instant the EV returns, local-clock time of day. Earlier than the jittered leave
    /// time means the return happens the following calendar day.
    pub return_time: chrono::NaiveTime,
    /// Uniform jitter applied to `return_time`, in minutes (± this amount).
    #[serde(default = "usage_day_default::jitter_min")]
    pub return_jitter_min: f64,
    /// Probability \[0.0, 1.0\] the EV leaves at all on a day of this type.
    #[serde(default = "usage_day_default::leave_probability")]
    pub leave_probability: f64,
    /// Mean state-of-charge drop while away (%, 0-100).
    pub soc_drop_pct_mean: f64,
    /// Gaussian jitter (standard deviation) on the SoC drop (%, 0-100).
    #[serde(default = "usage_day_default::soc_drop_pct_stddev")]
    pub soc_drop_pct_stddev: f64,
}

/// The defaults of a usage day's optional keys.
mod usage_day_default {
    pub(super) fn jitter_min() -> f64 {
        15.0
    }
    pub(super) fn leave_probability() -> f64 {
        1.0
    }
    pub(super) fn soc_drop_pct_stddev() -> f64 {
        2.0
    }
}

// ── Heater ───────────────────────────────────────────────────────────────────

/// Read straight from the profile's `assets:` entry (R-159, through `profile::schema::HeaterConfig`): every key a profile omits takes
/// `Default` below, the one place the defaults are written.
#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct HeaterParams {
    pub id: String,
    pub max_kw: f64,
    pub temp_initial_c: f64,
    pub temp_min_c: f64,
    pub temp_max_c: f64,
    /// True hard safety ceiling, above `temp_max_c`. Only reachable in `Absorb` mode. Resolved by
    /// `HeaterConfig` (defaults to `temp_max_c`), not read here.
    #[serde(skip)]
    pub temp_safety_max_c: f64,
    /// The target (°C) a request aims for when it states none; `None` = the heater declares none.
    pub default_target_temp_c: Option<f64>,
    /// Thermostat deadband (°C) applied at both ends of the band — see
    /// `assets::heater::Heater::thermostat_delta_c`.
    pub thermostat_delta_c: f64,
    /// Number of switchable power stages. A two-stage 3-phase resistive element
    /// gives levels {0, max_kw/2, max_kw}; a single-stage one gives {0, max_kw}.
    /// Levels are always evenly spaced at `max_kw / power_stages` — that spacing
    /// is what lets the MILP encode the tier as one integer instead of a binary
    /// per level (see `heater_milp.rs`).
    pub power_stages: u8,
    /// Thermal mass (kWh/°C). Resolved by `HeaterConfig` (a tank's `volume_l` wins over a stated
    /// mass), not read here.
    #[serde(skip)]
    pub thermal_mass_kwh_per_c: f64,
    /// Newton cooling coefficient (kW/°C): `loss_kw = k_loss_kw_per_c × (temp_c − ambient_temp_c)`.
    /// A well-insulated 200 L hot-water tank is about 0.003-0.005 kW/°C.
    pub k_loss_kw_per_c: f64,
    /// Constant simulated hot-water draw (kW thermal), modelling daily usage.
    pub draw_kw: f64,
    /// Relay switching penalty [EUR/switch event] in the MILP objective, against relay wear.
    pub switching_penalty_eur: f64,
    /// Override for auto-computed terminal energy reward [EUR/kWh].
    /// None → auto-compute from avg import tariff + c_ctrl_imp_malus.
    /// Some(0.0) → disabled. Some(x) → fixed at x EUR/kWh.
    pub c_terminal_eur_kwh: Option<f64>,
}

impl Default for HeaterParams {
    fn default() -> Self {
        Self {
            id: crate::ids::ASSET_HEATER.to_string(),
            max_kw: 5.0,
            temp_initial_c: 20.0,
            temp_min_c: 18.0,
            temp_max_c: 23.0,
            temp_safety_max_c: 23.0,
            default_target_temp_c: None,
            thermostat_delta_c: 3.0,
            power_stages: 2,
            thermal_mass_kwh_per_c: 2.0,
            k_loss_kw_per_c: 0.1,
            draw_kw: 0.0,
            switching_penalty_eur: 0.01,
            c_terminal_eur_kwh: None,
        }
    }
}

/// Thermal energy stored above `temp_min_c` (kWh) — the single temp↔energy
/// conversion `assets::heater::Heater` (live simulator), `assets::heater_milp`
/// (MILP planning), and `controller::milp_planner::asset_port::heater_future_state`
/// (MILP-result-to-state mapping) all previously reimplemented independently
/// (heater-thermal-conversion-consolidation, Phase 4 of
/// `docs/plans/asset-competence-assurance-master-plan.md`) — domain-owned here
/// so a future fourth call site has a function to call instead of a formula to
/// copy. Deliberately does NOT clamp to `[0, e_max]`: callers that need bounds
/// (e.g. `Heater::plan_trajectory`) apply them explicitly, since `e_max` itself
/// depends on `temp_max_c`, a third parameter this function has no reason to take.
pub fn heater_energy_above_min_kwh(
    temp_c: f64,
    temp_min_c: f64,
    thermal_mass_kwh_per_c: f64,
) -> f64 {
    (temp_c - temp_min_c) * thermal_mass_kwh_per_c
}

/// Inverse of `heater_energy_above_min_kwh`: temperature from stored energy.
pub fn heater_temp_c_from_energy(e_kwh: f64, temp_min_c: f64, thermal_mass_kwh_per_c: f64) -> f64 {
    temp_min_c + e_kwh / thermal_mass_kwh_per_c
}

// ── Stored energy to state of charge ─────────────────────────────────────────
// These live here, beside the heater's own energy/temperature pair above, so that
// one implementation serves both rings. `assets/` may import `entities/` and so
// may `controller/`, but `controller/milp_planner` must never import
// `crate::assets::` (`ven-architecture`) — which is why reading a solved energy
// variable back as a state of charge previously existed twice, once on the asset
// and once as a "Mirrors ..." copy in `milp_planner::asset_port`. The copies were
// identical; the boundary, not a behaviour difference, is what produced them
// (R-73).

/// State of charge (0..1) from the energy stored in a battery.
pub fn battery_soc_from_energy(e_kwh: f64, capacity_kwh: f64) -> f64 {
    (e_kwh / capacity_kwh).clamp(0.0, 1.0)
}

/// A vehicle's state of charge held to the 0..1 a fraction of a pack can be.
pub fn ev_soc_clamped(soc_frac: f64) -> f64 {
    soc_frac.clamp(0.0, 1.0)
}

// ── PV ───────────────────────────────────────────────────────────────────────

/// Read straight from the profile's `assets:` entry (R-159, through `profile::schema::PvConfig`): every key a profile omits takes
/// `Default` below, the one place the defaults are written.
#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct PvParams {
    pub id: String,
    pub rated_kw: f64,
    /// Inverter's true AC output capability (kW); distinct from `rated_kw` (DC panel peak).
    /// Resolved by `PvConfig` from the profile's `inverter_max_kw`, defaulting to `rated_kw`.
    #[serde(skip)]
    pub inverter_max_kw: f64,
    /// Lifecycle/embodied carbon intensity of self-generated PV energy, gCO2eq/kWh —
    /// reporting-only (ledger `co2_kg`, BL-16), distinct from the grid-carbon signal
    /// (`g_imp_kgco2_kwh`) and does not enter the planner objective.
    pub co2_g_kwh: f64,
}

/// IPCC AR5 harmonized median for utility-scale crystalline-silicon PV; typical
/// literature range ~20-50 gCO2eq/kWh depending on module technology and
/// manufacturing location.
pub const DEFAULT_PV_CO2_G_KWH: f64 = 40.0;

impl Default for PvParams {
    fn default() -> Self {
        Self {
            id: crate::ids::ASSET_PV.to_string(),
            rated_kw: 5.0,
            inverter_max_kw: 5.0,
            co2_g_kwh: DEFAULT_PV_CO2_G_KWH,
        }
    }
}

impl PvParams {
    /// The profile's sin-model PV curve. Test-only since W3: the planner reads the live PV's own
    /// forecast (`PvInverter::uncurtailed_power_kw_at`); the planner tests build their PV from
    /// this curve so every recorded plan keeps its numbers.
    #[cfg(test)]
    pub fn forecast_kw(&self, ts: chrono::DateTime<chrono::Utc>) -> f64 {
        use chrono::Timelike;
        let hour = ts.hour() as f64 + ts.minute() as f64 / 60.0;
        if (6.0..=18.0).contains(&hour) {
            let angle = std::f64::consts::PI * (hour - 6.0) / 12.0;
            (angle.sin().max(0.0) * self.rated_kw)
                .max(0.0)
                .min(self.inverter_max_kw)
        } else {
            0.0
        }
    }
}

/// Which source produced the currently-resolved PV generation limit. `None` means neither
/// the plan nor a live capacity source is imposing a limit. On a tie (plan and capacity
/// resolve to the same limit value), `Plan` wins — see `docs/reference/KEY_LEARNINGS.md` (PV Curtailment History).
/// R-59: `CommsLoss` is listed last so it wins exact ties over every other source, including
/// `Manual` — a comms-loss safety fallback should win against a possibly-stale manual override
/// left over from before the VTN became unreachable.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum PvCurtailmentSource {
    #[default]
    None,
    Plan,
    Capacity,
    /// The deviation arbiter tightened the generation limit as a backstop lever
    /// (see `docs/architecture/VEN_ARCHITECTURE.md`'s Deviation Arbiter section, only
    /// offered once battery/EV/heater levers are exhausted). See `controller::arbiter`.
    Arbiter,
    /// An operator/tester manually set `SimInjectState.pv_generation_limit_kw` — the most
    /// deliberate/explicit source, so it wins exact ties against every other source
    /// except `CommsLoss`.
    Manual,
    /// R-59: VTN communication-loss safety fail-safe — curtails to a debounced
    /// `max_power_pct` of `inverter_max_kw`. See `controller::dispatcher::resolve_pv_generation_limit_kw`.
    CommsLoss,
}

impl PvCurtailmentSource {
    /// Whether `self` is the more authoritative source of the two when a recorder must
    /// name ONE source for a window of samples. Declaration order is the rank
    /// (`CommsLoss` highest, `None` lowest) — the same order the type documents for exact
    /// ties. This answers "which source to report", not "which limit applies"; the tightest
    /// limit still decides the latter (`controller::dispatcher::resolve_pv_generation_limit_kw`).
    pub fn outranks(self, other: Self) -> bool {
        self.as_f64() > other.as_f64()
    }

    /// Numeric encoding for the flattened `state_values()` map (which is `HashMap<String, f64>`):
    /// `0.0` = none, `1.0` = plan, `2.0` = capacity, `3.0` = arbiter, `4.0` = manual, `5.0` = comms-loss.
    pub fn as_f64(self) -> f64 {
        match self {
            PvCurtailmentSource::None => 0.0,
            PvCurtailmentSource::Plan => 1.0,
            PvCurtailmentSource::Capacity => 2.0,
            PvCurtailmentSource::Arbiter => 3.0,
            PvCurtailmentSource::Manual => 4.0,
            PvCurtailmentSource::CommsLoss => 5.0,
        }
    }
}

// ── PV weather-sourced forecast (additive — see PvParams above for the
//    sin-model path used by the simulator; this is the real-weather path,
//    docs/architecture/weather_forecast.md) ─────────────────────────────────

pub use lab_forecast::pv_params::PvForecastParams;

/// Each PV array's weather-forecast params, by asset id (W5b): the arrays whose profile entry
/// has a `weather:` block.
pub type PvWeatherParams = std::collections::BTreeMap<String, PvForecastParams>;

/// Which asset each external feed belongs to (W5b): each PV array's weather geometry, and the
/// asset each real-measurement feed measures (the profile-level half of the two-gate design).
/// Read once from the profile at startup.
#[derive(Debug, Clone, Default)]
pub struct AssetFeedConfig {
    pub pv_weather: PvWeatherParams,
    /// Each array's PV model card for the Weather page, by asset id (the arrays of `pv_weather`).
    pub pv_model_cards: std::collections::BTreeMap<String, lab_forecast::pv_profile::PvModelCard>,
    pub measured_pv: Option<String>,
    pub measured_base_load: Option<String>,
}

// ── BaseLoad ─────────────────────────────────────────────────────────────────

/// Read straight from the profile's `assets:` entry (R-159, through `profile::schema::BaseLoadConfig`): every key a profile omits takes
/// `Default` below, the one place the defaults are written.
#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct BaseLoadParams {
    pub id: String,
    pub baseline_kw: f64,
    /// Simulated appliance draw bumps (coffee/cooking/TV etc.); none by default.
    pub spikes: Vec<ApplianceSpikeParams>,
}

impl Default for BaseLoadParams {
    fn default() -> Self {
        Self {
            id: crate::ids::ASSET_BASE_LOAD.to_string(),
            baseline_kw: 0.5,
            spikes: Vec::new(),
        }
    }
}

/// One simulated appliance draw (a trapezoidal pulse) centred on `center_hour`, with day-to-day
/// jitter in timing and a `probability` (0.0-1.0) that it fires at all on a given simulated day.
/// Read straight from a base-load entry's `spikes:` list; `center_hour` and `amplitude_kw` must
/// be stated, the rest default as below.
#[derive(Debug, Clone, Deserialize)]
pub struct ApplianceSpikeParams {
    pub center_hour: f64,
    #[serde(default = "spike_default::jitter_h")]
    pub jitter_h: f64,
    pub amplitude_kw: f64,
    /// Total on-period width in hours (ramp-up + plateau + ramp-down).
    #[serde(default = "spike_default::duration_h")]
    pub duration_h: f64,
    /// Linear transition width at each edge, in hours.
    #[serde(default = "spike_default::ramp_h")]
    pub ramp_h: f64,
    #[serde(default = "spike_default::probability")]
    pub probability: f64,
    /// `0`=Monday..`6`=Sunday; empty (the default) means every day.
    #[serde(default)]
    pub weekdays: Vec<u8>,
}

/// The defaults of a spike's optional keys.
mod spike_default {
    pub(super) fn jitter_h() -> f64 {
        0.25
    }
    pub(super) fn duration_h() -> f64 {
        0.5
    }
    pub(super) fn ramp_h() -> f64 {
        0.05
    }
    pub(super) fn probability() -> f64 {
        1.0
    }
}

// ── Dispatch enum ─────────────────────────────────────────────────────────────

#[derive(Debug, Clone)]
pub enum AssetParams {
    Battery(BatteryParams),
    Ev(EvParams),
    Heater(HeaterParams),
    Pv(PvParams),
    BaseLoad(BaseLoadParams),
}

impl AssetParams {
    /// This asset's id, as the simulator roster keys it.
    pub fn id(&self) -> &str {
        match self {
            AssetParams::Battery(p) => &p.id,
            AssetParams::Ev(p) => &p.id,
            AssetParams::Heater(p) => &p.id,
            AssetParams::Pv(p) => &p.id,
            AssetParams::BaseLoad(p) => &p.id,
        }
    }

    /// What a kWh still stored in this asset is worth at the end of the
    /// planning horizon — without it the solver empties every store on the
    /// last slot, since nothing past the horizon pays for the energy.
    ///
    /// Zero for an asset that stores nothing. The EV is deliberately zero
    /// too: its deadline constraint already carries the charging incentive.
    ///
    /// Declared here, beside the `c_terminal_eur_kwh` fields it falls back
    /// from, rather than as a `match` on the asset kind at each of the two
    /// call sites that used to need one (`services::planning` computing the
    /// numbers, `simulator::plan_context` re-dispatching them by kind string).
    pub fn terminal_value_eur_kwh(
        &self,
        avg_import_eur_kwh: f64,
        ctrl_import_malus_eur_kwh: f64,
    ) -> f64 {
        match self {
            // A tank's stored heat displaces an import it would otherwise
            // have to make, controllable-import malus included.
            AssetParams::Heater(h) => h
                .c_terminal_eur_kwh
                .unwrap_or(avg_import_eur_kwh + ctrl_import_malus_eur_kwh),
            // A battery's stored kWh only returns `round_trip_efficiency` of
            // itself to the site.
            AssetParams::Battery(b) => b
                .c_terminal_eur_kwh
                .unwrap_or(avg_import_eur_kwh * b.round_trip_efficiency),
            AssetParams::Ev(_) | AssetParams::Pv(_) | AssetParams::BaseLoad(_) => 0.0,
        }
    }
}

pub use super::request_slice::{
    AssetRequestSlice, RequestDefaults, RequestKind, ThermalRequestDefaults,
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn heater_energy_above_min_kwh_zero_at_temp_min() {
        assert_eq!(heater_energy_above_min_kwh(18.0, 18.0, 2.0), 0.0);
    }

    #[test]
    fn heater_energy_above_min_kwh_scales_by_thermal_mass() {
        // 3C above min, 2 kWh/C -> 6 kWh stored.
        assert_eq!(heater_energy_above_min_kwh(21.0, 18.0, 2.0), 6.0);
    }

    #[test]
    fn heater_temp_c_from_energy_is_the_exact_inverse() {
        let (temp_c, temp_min_c, mass) = (23.5, 18.0, 2.5);
        let e_kwh = heater_energy_above_min_kwh(temp_c, temp_min_c, mass);
        assert!((heater_temp_c_from_energy(e_kwh, temp_min_c, mass) - temp_c).abs() < 1e-9);
    }

    // ── Stored energy to state of charge ─────────────────────────────────────
    // Carried over from `Battery::future_state_values` and
    // `EvCharger::future_state_values_at` when R-73 deleted those duplicates:
    // the assertions follow the implementation they were always about.

    #[test]
    fn battery_soc_from_energy_is_the_stored_fraction() {
        // 5 kWh of a 10 kWh pack -> half charged.
        assert!((battery_soc_from_energy(5.0, 10.0) - 0.5).abs() < 1e-9);
    }

    #[test]
    fn battery_soc_from_energy_clamps_both_ends() {
        assert_eq!(battery_soc_from_energy(-1.0, 10.0), 0.0);
        assert_eq!(battery_soc_from_energy(15.0, 10.0), 1.0);
    }

    #[test]
    fn ev_soc_clamped_passes_a_valid_fraction_through() {
        assert!((ev_soc_clamped(0.65) - 0.65).abs() < 1e-9);
    }

    #[test]
    fn ev_soc_clamped_clamps_both_ends() {
        assert_eq!(ev_soc_clamped(-0.1), 0.0);
        assert_eq!(ev_soc_clamped(1.5), 1.0);
    }

    #[test]
    fn curtailment_sources_rank_in_declaration_order() {
        use PvCurtailmentSource::*;
        let ranked = [None, Plan, Capacity, Arbiter, Manual, CommsLoss];
        for (i, lower) in ranked.iter().enumerate() {
            for higher in &ranked[i + 1..] {
                assert!(higher.outranks(*lower), "{higher:?} outranks {lower:?}");
                assert!(
                    !lower.outranks(*higher),
                    "{lower:?} does not outrank {higher:?}"
                );
            }
            assert!(!lower.outranks(*lower), "a source does not outrank itself");
        }
    }
}
