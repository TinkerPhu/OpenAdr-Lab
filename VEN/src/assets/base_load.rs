//! The base-load asset: the house's uncontrollable draw, a configured baseline plus appliance pulses, and how it
//! answers the `Asset` and MILP questions. The authority on base-load power; forecasts reach it as injected
//! inputs and it never schedules anything.

use chrono::{DateTime, Datelike, Duration, Timelike, Utc};
use rand::rngs::StdRng;
use rand::{Rng, SeedableRng};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

use super::own_state::{own, own_mut};
use super::{
    Asset, AssetCapability, AssetFlexibilityFloor, AssetState, ControlDescriptor, ControlKind,
    KeyFeature, LoadWindowStats, TickOverridable, TickOverrides,
};
use crate::entities::asset::{ComfortRate, CompletionPolicy, PowerAdjustability, SetpointResponse};
use crate::entities::asset_params::{ApplianceSpikeParams, BaseLoadParams};

/// One configured appliance's daily draw: a trapezoidal power pulse
/// centered on `center_hour` — flat at `amplitude_kw` for the plateau,
/// with a short linear ramp on each edge — plus day-to-day jitter in
/// both timing and magnitude, an optional weekday restriction, and a
/// `probability` that it fires at all on a given day. Sourced from a
/// profile's `base_load.spikes` list (see `entities::asset_params::ApplianceSpikeParams`);
/// empty by default (no configured noise).
///
/// A trapezoid (not a Gaussian) is used deliberately: a Gaussian's tails
/// never reach zero, so its energy integral (`amplitude × sigma × √(2π)`)
/// is uncontrollably larger than a real appliance's on-period draw. A
/// trapezoid's energy is directly `≈ amplitude_kw × (duration_h − ramp_h)`
/// — settable to match a real appliance session.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct AppliancePattern {
    /// Distinguishes this spike's jitter seed from the others' in the same
    /// list (so their day-to-day draws don't move in lockstep). Derived
    /// from the spike's position in the configured list, not stored in YAML.
    seed_tag: u64,
    center_hour: f64,
    jitter_h: f64,
    amplitude_kw: f64,
    /// Total on-period width in hours (ramp-up + plateau + ramp-down).
    duration_h: f64,
    /// Linear transition width at each edge, in hours. `0.0` (or `>=
    /// duration_h/2`) degenerates to a plain rectangular pulse.
    ramp_h: f64,
    probability: f64,
    /// `0`=Monday..`6`=Sunday; empty means every day.
    weekdays: Vec<u8>,
}

impl AppliancePattern {
    fn from_params(index: usize, p: &ApplianceSpikeParams) -> Self {
        Self {
            seed_tag: index as u64 + 1,
            center_hour: p.center_hour,
            jitter_h: p.jitter_h,
            amplitude_kw: p.amplitude_kw,
            duration_h: p.duration_h,
            ramp_h: p.ramp_h,
            probability: p.probability,
            weekdays: p.weekdays.clone(),
        }
    }
}

/// Trapezoidal pulse value at horizontal distance `dist_h` from center:
/// full `amplitude` on the plateau, a linear ramp down to `0.0` across
/// the outer `ramp_h` band on each side, `0.0` beyond `duration_h / 2`.
fn trapezoid_kw(amplitude: f64, dist_h: f64, duration_h: f64, ramp_h: f64) -> f64 {
    let half = duration_h / 2.0;
    if dist_h >= half {
        0.0
    } else if ramp_h <= 0.0 || dist_h <= half - ramp_h {
        amplitude
    } else {
        amplitude * (half - dist_h) / ramp_h
    }
}

/// Base load config. Fixed background consumption (positive = import).
/// Non-flexible — planner never schedules allocations for this asset.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BaseLoad {
    pub baseline_kw: f64,
    /// Original profile value — used for snap-back when inject override is released.
    pub baseline_kw_profile: f64,
    /// Configured appliance-noise spikes (coffee/cooking/TV etc.), empty
    /// when the profile declares none.
    patterns: Vec<AppliancePattern>,
    /// Real measured baseline-load power for this tick (kW, import-positive),
    /// via `entities::measurement::resolve_measured_kw` — replaces the
    /// synthetic natural-profile+noise base outright when present (simple
    /// replace, unlike PV's 3-tier precedence: baseline has no intermediate
    /// forecast tier). `None` when no measurement feed is configured, the
    /// profile doesn't enable it (`measurements.base_load_enabled`), or the
    /// cached reading has gone stale. Set each tick by the sim loop. NOT
    /// from YAML.
    #[serde(default)]
    pub measured_load_kw: Option<f64>,
    /// Learned base-load heuristic (BL-40), the same one `natural_base_kw`'s
    /// live tier already reads — `base-load-competence-consolidation`: gives
    /// `forecast_kw_at` the one thing it needs to answer for a point beyond
    /// `now` that a flat `baseline_kw_profile` can't. Set each tick by the
    /// sim loop. NOT from YAML. Not persisted (`#[serde(skip)]`): refreshed
    /// every tick from the live heuristics store regardless.
    #[serde(skip)]
    pub heuristic: Option<crate::entities::design_vocabulary::AssetHeuristics>,
    /// The forecaster's retained base-load series (`docs/architecture/forecast_publication.md`), handed in
    /// each tick while it is usable. It outranks the VEN's own learned heuristic for the points it covers;
    /// outside its steps the heuristic answers. NOT from YAML, not persisted.
    #[serde(skip)]
    pub received_series: Option<lab_forecast::received_pv::ReceivedSeries>,
    /// Mean and peak of the recorded load over the trailing `LOAD_WINDOW_DAYS`, for the
    /// key-features display. Injected by the hourly `tasks::base_load_window` job (the
    /// history store is acquisition; reading it as "what this load typically draws" is
    /// this asset's). `None` until a record exists. NOT from YAML, not persisted.
    #[serde(skip)]
    observed_window: Option<LoadWindowStats>,
    /// A released slider override's offset from the natural load (kW), as the sim's smoothing
    /// resolved it this tick, and the EMA factor it decays with (per 300 s plan step). Handed in
    /// each tick (`TickOverrides`) so `forecast_kw_at` fades it as the live tick will. NOT from
    /// YAML, not persisted.
    #[serde(skip)]
    pub load_offset_kw: f64,
    #[serde(skip, default = "default_load_alpha")]
    pub load_alpha: f64,
    /// When `load_offset_kw` was handed in (the tick's `now`), the instant its fade is measured
    /// from, like `PvInverter.live_inputs_at`. `None` before the first tick. NOT persisted.
    #[serde(skip)]
    pub offset_at: Option<DateTime<Utc>>,
}

fn default_load_alpha() -> f64 {
    crate::entities::sim_inject::DEFAULT_BASE_LOAD_ALPHA
}

/// BaseLoad mutable state.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BaseLoadState {
    /// Actual power last tick. Always ≥ 0 (consumption only). Unit: kW.
    pub actual_power_kw: f64,
}

impl BaseLoad {
    pub fn from_params(cfg: &BaseLoadParams) -> Self {
        Self {
            baseline_kw: cfg.baseline_kw,
            baseline_kw_profile: cfg.baseline_kw,
            patterns: cfg
                .spikes
                .iter()
                .enumerate()
                .map(|(i, s)| AppliancePattern::from_params(i, s))
                .collect(),
            measured_load_kw: None,
            heuristic: None,
            received_series: None,
            observed_window: None,
            load_offset_kw: 0.0,
            load_alpha: default_load_alpha(),
            offset_at: None,
        }
    }

    /// Replace the trailing-window summary (`None` while the history holds no record).
    pub fn set_observed_window(&mut self, window: Option<LoadWindowStats>) {
        self.observed_window = window;
    }

    /// Deterministic simulated appliance noise \[kW\] for `now`: additive
    /// trapezoidal pulses around this asset's configured spike times
    /// (coffee/cooking/TV-and-lights etc., from the profile's
    /// `base_load.spikes` list), jittered per calendar day (seeded by
    /// day-ordinal + spike tag) so the same simulated day always
    /// reproduces the same pattern — reproducible in tests — while still
    /// varying non-trivially day to day. A spike restricted to specific
    /// `weekdays` contributes `0.0` outright on any other day. Exists so
    /// BL-14's learned heuristics (Phase 5 WP5.2) have a real daily/weekly
    /// shape to fit instead of a perfectly flat baseline. Returns `0.0`
    /// when no spikes are configured (unconfigured profiles keep today's
    /// flat behavior).
    /// The load before any Behaviour-B offset: a real measurement if present,
    /// else the learned heuristic tier (BL-40), else profile + simulated
    /// appliance noise. `measured_kw` is passed rather than read from
    /// `self.measured_load_kw` so `SimState::peek_base_load_kw` — which previews
    /// a tick before `tick()` writes that field — can share this precedence
    /// instead of mirroring it by hand.
    pub fn natural_base_kw(
        &self,
        measured_kw: Option<f64>,
        heuristic_kw: Option<f64>,
        now: DateTime<Utc>,
    ) -> f64 {
        measured_kw
            .or(heuristic_kw)
            .unwrap_or_else(|| self.baseline_kw_profile + self.appliance_noise_kw(now))
    }

    pub fn appliance_noise_kw(&self, now: DateTime<Utc>) -> f64 {
        let day_ordinal = now.date_naive().num_days_from_ce() as u64;
        let weekday = now.weekday().num_days_from_monday() as u8;
        let hour = now.hour() as f64 + now.minute() as f64 / 60.0 + now.second() as f64 / 3600.0;

        self.patterns
            .iter()
            .map(|p| {
                if !p.weekdays.is_empty() && !p.weekdays.contains(&weekday) {
                    return 0.0;
                }
                let seed = day_ordinal
                    .wrapping_mul(0x9E37_79B9_7F4A_7C15)
                    .wrapping_add(p.seed_tag);
                let mut rng = StdRng::seed_from_u64(seed);
                let center_jitter_h: f64 = rng.gen_range(-p.jitter_h..p.jitter_h);
                let amplitude_jitter: f64 = rng.gen_range(0.7..1.3);
                let fires_today: f64 = rng.gen_range(0.0..1.0);
                if fires_today > p.probability {
                    return 0.0;
                }
                let center = p.center_hour + center_jitter_h;
                let amplitude = p.amplitude_kw * amplitude_jitter;
                let dist_h = (hour - center).abs();
                trapezoid_kw(amplitude, dist_h, p.duration_h, p.ramp_h)
            })
            .sum()
    }

    pub fn initial_state(cfg: &BaseLoadParams) -> BaseLoadState {
        BaseLoadState {
            actual_power_kw: cfg.baseline_kw,
        }
    }

    /// Pure physics step. Always returns baseline_kw; setpoint and state are ignored.
    pub fn step_inner(
        &self,
        _state: &BaseLoadState,
        _setpoint_kw: f64,
        _dt: Duration,
    ) -> (BaseLoadState, f64) {
        let actual_kw = self.baseline_kw;
        (
            BaseLoadState {
                actual_power_kw: actual_kw,
            },
            actual_kw,
        )
    }

    /// Import-only, non-curtailable: `baseline_kw` is clamped `>= 0` in
    /// `update_config`, so base load never exports — `max_export_kw` is
    /// pinned to 0 rather than mirroring the import-side value (see
    /// `AssetCapability`'s doc comment for the general rule).
    pub fn capability_inner(&self, state: &BaseLoadState) -> AssetCapability {
        AssetCapability {
            max_export_kw: 0.0,
            max_import_kw: state.actual_power_kw,
            adjustability: PowerAdjustability::None,
            // Follows no setpoint at all: it draws what it draws.
            response: SetpointResponse::fixed(state.actual_power_kw),
        }
    }

    /// Import side: non-controllable, floor equals ceiling — uses the live
    /// actual value, not the learned heuristic (they can diverge, see
    /// `services::forecast`), matching what `capability_inner` reports.
    /// Export side: pinned to 0, same as `capability_inner` — base load
    /// structurally never exports.
    pub fn flexibility_floor_inner(&self, state: &BaseLoadState) -> AssetFlexibilityFloor {
        AssetFlexibilityFloor {
            min_export_kw: 0.0,
            min_import_kw: state.actual_power_kw,
        }
    }

    pub fn state_values(&self, _state: &BaseLoadState) -> HashMap<String, f64> {
        let mut m = HashMap::new();
        m.insert("baseline_kw".into(), self.baseline_kw);
        m
    }

    pub fn reset(&self, _state: &mut BaseLoadState, _values: HashMap<String, f64>) {}

    /// `base-load-competence-consolidation`: the received series, else the learned heuristic,
    /// else the static configured baseline (`baseline_kw_profile`, NOT the live-mutated
    /// `baseline_kw` — using the live field would hold whatever the current tick resolved to flat
    /// forever, the exact bug this method exists to fix), plus a released slider override's
    /// offset faded from `offset_at` to `ts` exactly as the live tick fades it, never below zero.
    pub(crate) fn forecast_kw_at(&self, ts: DateTime<Utc>) -> f64 {
        use crate::simulator::BaseLoadSmoothingState as Smoothing;
        let natural_kw = self
            .received_series
            .as_ref()
            .and_then(|series| series.at(ts))
            .or_else(|| self.heuristic.as_ref().map(|h| h.sample_kw(ts)))
            .unwrap_or(self.baseline_kw_profile);
        let elapsed_s = self
            .offset_at
            .map_or(0.0, |at| (ts - at).num_seconds().max(0) as f64);
        let offset_kw =
            Smoothing::decayed_offset_kw(self.load_offset_kw, elapsed_s, self.load_alpha);
        Smoothing::baseline_kw(natural_kw, offset_kw)
    }
}

impl super::capability_traits::MilpParticipant for BaseLoad {
    /// The base load takes part in the plan with its own forecast (`forecast_kw_at`): fixed
    /// load the plan balances around, never dispatches and never curtails.
    fn build_milp_context(
        &self,
        inputs: &super::MilpBuildInputs<'_>,
    ) -> Box<dyn crate::controller::milp_planner::AssetMilpContext> {
        let forecast_kw = inputs.cum_s[..inputs.n]
            .iter()
            .map(|&s| self.forecast_kw_at(inputs.now + chrono::Duration::seconds(s)))
            .collect();
        Box::new(crate::controller::milp_planner::ForecastMilpContext {
            asset_id: inputs.asset_id.to_string(),
            role: crate::controller::milp_planner::ForecastRole::Load,
            forecast_kw,
            curtailable: false,
        })
    }
}

impl Asset for BaseLoad {
    fn surplus_claim_rank(&self) -> Option<u8> {
        None
    }

    fn as_milp_participant(&self) -> Option<&dyn super::capability_traits::MilpParticipant> {
        Some(self)
    }

    fn learns_observed_window(&self) -> bool {
        true
    }

    fn set_observed_window(&mut self, window: Option<LoadWindowStats>) {
        BaseLoad::set_observed_window(self, window);
    }

    fn key_features(&self, _state: &AssetState) -> Vec<KeyFeature> {
        let feature = |label: &str, kw: Option<f64>| match kw {
            Some(kw) => KeyFeature::power_kw(label, kw),
            None => KeyFeature::new(label, "-"),
        };
        vec![
            feature("avg", self.observed_window.map(|w| w.avg_kw)),
            feature("max", self.observed_window.map(|w| w.max_kw)),
        ]
    }

    fn step(&self, state: &AssetState, setpoint_kw: f64, dt: Duration) -> (AssetState, f64) {
        let s: &BaseLoadState = own(state);
        let (ns, p) = self.step_inner(s, setpoint_kw, dt);
        (AssetState::BaseLoad(ns), p)
    }

    fn capability(&self, state: &AssetState) -> AssetCapability {
        let s: &BaseLoadState = own(state);
        self.capability_inner(s)
    }

    fn flexibility_floor(&self, state: &AssetState) -> AssetFlexibilityFloor {
        let s: &BaseLoadState = own(state);
        self.flexibility_floor_inner(s)
    }

    fn default_setpoint(&self) -> f64 {
        self.baseline_kw
    }

    fn control_schema(&self) -> Vec<ControlDescriptor> {
        vec![
            ControlDescriptor {
                key: "base_load_kw".into(),
                label: "Base Load Override".into(),
                kind: ControlKind::Slider,
                min: Some(0.0),
                max: Some(6.0),
                unit: "kW".into(),
                display_scale: None,
                nullable: false,
            },
            ControlDescriptor {
                key: "base_load_alpha".into(),
                label: "Blend-back Speed".into(),
                kind: ControlKind::Slider,
                min: Some(0.01),
                max: Some(1.0),
                unit: "".into(),
                display_scale: None,
                nullable: false,
            },
        ]
    }

    fn update_config(&mut self, values: HashMap<String, f64>) {
        if let Some(&v) = values.get("baseline_kw") {
            self.baseline_kw = v.max(0.0);
        }
    }

    fn default_comfort_rates(&self) -> Vec<ComfortRate> {
        ComfortRate::price_curve(0.0, 0.0)
    }

    fn default_completion_policy(&self) -> CompletionPolicy {
        crate::entities::asset::CompletionPolicy::Stop
    }

    fn default_post_deadline_comfort_bid(&self) -> Option<f64> {
        None
    }

    fn state_values(&self, state: &AssetState) -> HashMap<String, f64> {
        let s: &BaseLoadState = own(state);
        Self::state_values(self, s)
    }

    fn reset(&self, state: &mut AssetState, values: HashMap<String, f64>) {
        let s: &mut BaseLoadState = own_mut(state);
        Self::reset(self, s, values)
    }

    // No as_milp_participant/as_request_resolvable/as_thermostat override —
    // BaseLoad implements none of D4's three capability traits, same as PV.

    fn as_tick_overridable(&mut self) -> Option<&mut dyn TickOverridable> {
        Some(self)
    }

    fn kind(&self) -> crate::entities::asset::AssetKind {
        crate::entities::asset::AssetKind::BaseLoad
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }

    fn clone_box(&self) -> Box<dyn Asset> {
        Box::new(self.clone())
    }
}

impl TickOverridable for BaseLoad {
    /// Moved here verbatim from `SimState::tick()`'s `AssetConfig::BaseLoad`
    /// match arm (design.md Decision D5), now reading the pre-resolved
    /// `base_load_baseline_kw` (see `SimState::tick()`'s pre-loop
    /// resolution, hoisted the same way PV's irradiance already is) rather
    /// than computing it inline. `state` unused — no `AssetState` mutation
    /// needed.
    fn apply_tick_overrides(&mut self, _state: &mut AssetState, overrides: &TickOverrides) {
        self.measured_load_kw = overrides.base_load_measured_kw;
        if let Some(baseline_kw) = overrides.base_load_baseline_kw {
            self.baseline_kw = baseline_kw;
        }
        self.heuristic = overrides.base_load_heuristic.clone();
        self.received_series = overrides.base_load_received.clone();
        self.load_offset_kw = overrides.base_load_offset_kw;
        self.load_alpha = overrides.base_load_alpha;
        self.offset_at = Some(overrides.now);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn base_load_state() -> AssetState {
        AssetState::BaseLoad(BaseLoad::initial_state(&BaseLoadParams::default()))
    }

    #[test]
    fn key_features_show_dashes_until_a_window_is_observed() {
        let bl = base_load_with_spikes(vec![]);
        assert_eq!(
            Asset::key_features(&bl, &base_load_state()),
            vec![KeyFeature::new("avg", "-"), KeyFeature::new("max", "-")]
        );
    }

    #[test]
    fn key_features_show_the_observed_window_average_and_max() {
        let mut bl = base_load_with_spikes(vec![]);
        bl.set_observed_window(LoadWindowStats::from_power_kw([0.2, 0.4, 1.8]));
        assert_eq!(
            Asset::key_features(&bl, &base_load_state()),
            vec![
                KeyFeature::new("avg", "0.80 kW"),
                KeyFeature::new("max", "1.80 kW")
            ]
        );
    }

    // jitter_h is kept well under duration_h/2 - ramp_h (0.095) so that tests
    // sampling at the exact center_hour instant reliably land in the plateau
    // regardless of the per-day jitter draw — day-to-day variation is still
    // exercised via the independent amplitude jitter (0.7x-1.3x).
    fn coffee_spike() -> ApplianceSpikeParams {
        ApplianceSpikeParams {
            center_hour: 8.0,
            jitter_h: 0.05,
            amplitude_kw: 1.2,
            duration_h: 0.25,
            ramp_h: 0.03,
            probability: 1.0,
            weekdays: vec![],
        }
    }

    fn base_load_with_spikes(spikes: Vec<ApplianceSpikeParams>) -> BaseLoad {
        BaseLoad::from_params(&BaseLoadParams {
            baseline_kw: 0.3,
            spikes,
            ..BaseLoadParams::default()
        })
    }

    /// A released slider override's offset fades into the forecast as it does live (EMA factor
    /// per 300 s plan step), and the forecast never goes below zero, like the live baseline.
    #[test]
    fn forecast_kw_at_adds_the_fading_override_offset() {
        let mut bl = base_load_with_spikes(vec![]);
        let ts = Utc.with_ymd_and_hms(2026, 7, 20, 12, 0, 0).unwrap();
        bl.load_offset_kw = 1.0;
        bl.load_alpha = 0.1;
        bl.offset_at = Some(ts);
        assert!((bl.forecast_kw_at(ts) - 1.3).abs() < 1e-9);
        let five_min_later = ts + chrono::Duration::seconds(300);
        assert!((bl.forecast_kw_at(five_min_later) - (0.3 + 0.9)).abs() < 1e-9);
        bl.load_offset_kw = -5.0;
        assert_eq!(bl.forecast_kw_at(ts), 0.0);
    }

    #[test]
    fn forecast_kw_at_uses_heuristic_when_present() {
        let mut bl = base_load_with_spikes(vec![]);
        let mut daytime_profile_kw: [Vec<f64>; 7] = std::array::from_fn(|_| vec![0.0; 24]);
        daytime_profile_kw[0][8] = 4.0; // Monday 08:00 -> 4.0 kW
        bl.heuristic = Some(crate::entities::design_vocabulary::AssetHeuristics {
            asset_id: "base_load".to_string(),
            daytime_profile_kw,
            seasonal_factor: 1.0,
            last_updated: None,
            recent_mean_abs_error_kw: None,
        });
        let monday_8am = Utc.with_ymd_and_hms(2026, 7, 20, 8, 0, 0).unwrap(); // a Monday
        assert_eq!(bl.forecast_kw_at(monday_8am), 4.0);
    }

    #[test]
    fn forecast_kw_at_prefers_a_received_series_inside_its_steps_and_the_heuristic_outside() {
        let mut bl = base_load_with_spikes(vec![]);
        let mut daytime_profile_kw: [Vec<f64>; 7] = std::array::from_fn(|_| vec![0.0; 24]);
        daytime_profile_kw[0][8] = 4.0;
        daytime_profile_kw[0][12] = 5.0;
        bl.heuristic = Some(crate::entities::design_vocabulary::AssetHeuristics {
            asset_id: "base_load".to_string(),
            daytime_profile_kw,
            seasonal_factor: 1.0,
            last_updated: None,
            recent_mean_abs_error_kw: None,
        });
        let monday_8am = Utc.with_ymd_and_hms(2026, 7, 20, 8, 0, 0).unwrap();
        bl.received_series = Some(lab_forecast::received_pv::ReceivedSeries {
            start: monday_8am,
            step_s: 3600,
            values_kw: vec![0.7, 0.9],
        });
        assert_eq!(
            bl.forecast_kw_at(monday_8am),
            0.7,
            "inside the received steps"
        );
        assert_eq!(
            bl.forecast_kw_at(monday_8am + chrono::Duration::minutes(90)),
            0.9
        );
        let noon = Utc.with_ymd_and_hms(2026, 7, 20, 12, 0, 0).unwrap();
        assert_eq!(
            bl.forecast_kw_at(noon),
            5.0,
            "beyond the series the learned heuristic answers"
        );
    }

    #[test]
    fn forecast_kw_at_falls_back_to_baseline_kw_profile_without_heuristic() {
        let bl = base_load_with_spikes(vec![]); // baseline_kw_profile = 0.3, no heuristic
        let ts = Utc.with_ymd_and_hms(2026, 7, 20, 8, 0, 0).unwrap();
        assert_eq!(bl.forecast_kw_at(ts), 0.3);
    }

    #[test]
    fn flexibility_floor_import_equals_actual_power_kw_export_is_zero() {
        let bl = base_load_with_spikes(vec![]);
        let state = BaseLoadState {
            actual_power_kw: 0.87,
        };
        let floor = bl.flexibility_floor_inner(&state);
        assert_eq!(floor.min_export_kw, 0.0);
        assert_eq!(floor.min_import_kw, 0.87);
    }

    #[test]
    fn capability_max_export_kw_is_always_zero() {
        // Base load never exports — max_export_kw must not mirror the import value.
        let bl = base_load_with_spikes(vec![]);
        let state = BaseLoadState {
            actual_power_kw: 0.87,
        };
        let cap = bl.capability_inner(&state);
        assert_eq!(cap.max_export_kw, 0.0);
        assert_eq!(cap.max_import_kw, 0.87);
    }

    #[test]
    fn capability_reports_no_adjustability_with_no_power_steps() {
        let bl = base_load_with_spikes(vec![]);
        let state = BaseLoadState {
            actual_power_kw: 0.87,
        };
        let cap = bl.capability_inner(&state);
        assert_eq!(cap.adjustability, PowerAdjustability::None);
        assert!(cap.response.power_steps_kw.is_empty());
    }

    #[test]
    fn base_load_params_baseline() {
        let params = BaseLoadParams {
            baseline_kw: 1.5,
            ..BaseLoadParams::default()
        };
        assert!((params.baseline_kw - 1.5).abs() < f64::EPSILON);
    }

    // ── trapezoid_kw shape ────────────────────────────────────────────────

    #[test]
    fn trapezoid_kw_full_amplitude_at_center() {
        assert_eq!(trapezoid_kw(2.0, 0.0, 0.5, 0.05), 2.0);
    }

    #[test]
    fn trapezoid_kw_zero_outside_half_duration() {
        assert_eq!(trapezoid_kw(2.0, 0.3, 0.5, 0.05), 0.0); // 0.3 >= 0.25 (half)
    }

    #[test]
    fn trapezoid_kw_ramps_linearly_at_the_edge() {
        // half=0.25, ramp=0.05: plateau ends at dist=0.20; at dist=0.225
        // (halfway into the ramp band) expect ~half amplitude.
        let v = trapezoid_kw(2.0, 0.225, 0.5, 0.05);
        assert!(
            (v - 1.0).abs() < 1e-9,
            "expected ~1.0 kW halfway down the ramp, got {v}"
        );
    }

    #[test]
    fn trapezoid_kw_never_negative() {
        for i in 0..200 {
            let dist = i as f64 * 0.01;
            let v = trapezoid_kw(2.0, dist, 0.5, 0.05);
            assert!(v >= 0.0, "dist={dist} got {v}");
        }
    }

    #[test]
    fn trapezoid_kw_zero_ramp_is_a_rectangle() {
        assert_eq!(trapezoid_kw(2.0, 0.1, 0.5, 0.0), 2.0);
        assert_eq!(trapezoid_kw(2.0, 0.24, 0.5, 0.0), 2.0);
        assert_eq!(trapezoid_kw(2.0, 0.26, 0.5, 0.0), 0.0);
    }

    // ── appliance_noise_kw ───────────────────────────────────────────────

    #[test]
    fn appliance_noise_kw_peaks_near_named_hours() {
        let bl = base_load_with_spikes(vec![coffee_spike()]);
        let day = Utc.with_ymd_and_hms(2026, 7, 13, 0, 0, 0).unwrap();
        let coffee = bl.appliance_noise_kw(day + Duration::hours(8));
        let quiet_night = bl.appliance_noise_kw(day + Duration::hours(3));
        assert!(
            coffee > quiet_night,
            "8am (coffee) should draw more than 3am (quiet), got coffee={coffee}, night={quiet_night}"
        );
        assert!(coffee > 0.1, "expected a real bump near 8am, got {coffee}");
    }

    #[test]
    fn appliance_noise_kw_is_never_negative() {
        let bl = base_load_with_spikes(vec![coffee_spike()]);
        let day = Utc.with_ymd_and_hms(2026, 7, 13, 0, 0, 0).unwrap();
        for h in 0..24 {
            let kw = bl.appliance_noise_kw(day + Duration::hours(h));
            assert!(
                kw >= 0.0,
                "noise at hour {h} should be non-negative, got {kw}"
            );
        }
    }

    #[test]
    fn appliance_noise_kw_is_deterministic_for_same_instant() {
        let bl = base_load_with_spikes(vec![coffee_spike()]);
        let now = Utc.with_ymd_and_hms(2026, 7, 13, 8, 5, 0).unwrap();
        assert_eq!(bl.appliance_noise_kw(now), bl.appliance_noise_kw(now));
    }

    #[test]
    fn appliance_noise_kw_varies_day_to_day() {
        let bl = base_load_with_spikes(vec![coffee_spike()]);
        let day1 = Utc.with_ymd_and_hms(2026, 7, 13, 8, 0, 0).unwrap();
        let day2 = Utc.with_ymd_and_hms(2026, 7, 14, 8, 0, 0).unwrap();
        assert_ne!(
            bl.appliance_noise_kw(day1),
            bl.appliance_noise_kw(day2),
            "different calendar days should jitter to different values"
        );
    }

    #[test]
    fn appliance_noise_kw_is_zero_with_no_configured_spikes() {
        let bl = base_load_with_spikes(vec![]);
        let day = Utc.with_ymd_and_hms(2026, 7, 13, 8, 0, 0).unwrap();
        assert_eq!(
            bl.appliance_noise_kw(day),
            0.0,
            "unconfigured profiles must keep today's flat (no-noise) behavior"
        );
    }

    #[test]
    fn appliance_noise_kw_probability_zero_never_fires() {
        let mut spike = coffee_spike();
        spike.probability = 0.0;
        let bl = base_load_with_spikes(vec![spike]);
        let day = Utc.with_ymd_and_hms(2026, 7, 13, 8, 0, 0).unwrap();
        for d in 0..30 {
            let kw = bl.appliance_noise_kw(day + Duration::days(d));
            assert_eq!(kw, 0.0, "probability=0.0 must never fire, day offset {d}");
        }
    }

    #[test]
    fn appliance_noise_kw_probability_one_always_fires() {
        let bl = base_load_with_spikes(vec![coffee_spike()]); // probability: 1.0
        let day = Utc.with_ymd_and_hms(2026, 7, 13, 8, 0, 0).unwrap();
        for d in 0..30 {
            let kw = bl.appliance_noise_kw(day + Duration::days(d));
            assert!(
                kw > 0.0,
                "probability=1.0 must always fire, day offset {d}, got {kw}"
            );
        }
    }

    // ── weekday-conditional spikes ───────────────────────────────────────

    #[test]
    fn appliance_noise_kw_weekday_restricted_spike_is_silent_on_other_days() {
        // 2023-01-02 was a Monday, 2023-01-07 a Saturday.
        let mut weekday_only = coffee_spike();
        weekday_only.weekdays = vec![0, 1, 2, 3, 4]; // Mon-Fri
        let bl = base_load_with_spikes(vec![weekday_only]);

        let monday_8am = Utc.with_ymd_and_hms(2023, 1, 2, 8, 0, 0).unwrap();
        let saturday_8am = Utc.with_ymd_and_hms(2023, 1, 7, 8, 0, 0).unwrap();

        assert!(
            bl.appliance_noise_kw(monday_8am) > 0.0,
            "must fire on Monday"
        );
        assert_eq!(
            bl.appliance_noise_kw(saturday_8am),
            0.0,
            "must be silent on Saturday when restricted to Mon-Fri"
        );
    }

    #[test]
    fn appliance_noise_kw_weekend_restricted_spike_fires_only_on_weekend() {
        let mut weekend_only = coffee_spike();
        weekend_only.center_hour = 10.5;
        weekend_only.weekdays = vec![5, 6]; // Sat, Sun
        let bl = base_load_with_spikes(vec![weekend_only]);

        let saturday = Utc.with_ymd_and_hms(2023, 1, 7, 10, 30, 0).unwrap();
        let monday = Utc.with_ymd_and_hms(2023, 1, 2, 10, 30, 0).unwrap();

        assert!(
            bl.appliance_noise_kw(saturday) > 0.0,
            "must fire on Saturday"
        );
        assert_eq!(
            bl.appliance_noise_kw(monday),
            0.0,
            "must be silent on Monday when restricted to Sat/Sun"
        );
    }
}
