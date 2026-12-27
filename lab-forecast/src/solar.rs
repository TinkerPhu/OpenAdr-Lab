//! Solar position and clear-sky irradiance, and the PV series built from a forecast — see
//! `docs/architecture/weather_forecast.md`. The hour model itself is `pv_model`. Pure math, no I/O,
//! no `crate::profile` import.
//!
//! `fresh_weather_pv_series` (below) is the one staleness gate on weather PV: the
//! sim tick hands its series to the live `PvInverter` (`tasks::sim_tick::feeds`), which is
//! the PV's own forecast and so the planner's (R-50, W3). `weather_pv_forecast_series` is
//! the one translation of a `WeatherForecast` into PV output, shared with `GET /weather`.

use chrono::{DateTime, Datelike, Timelike, Utc};
use ts_rs::TS;

use crate::pv_model::hour_ac_kw;
use crate::pv_params::PvForecastParams;
use crate::pv_snow::{snow_coverage_trajectory, PvSnowState};
use crate::weather::{GeoPosition, WeatherForecast};

/// Sun position at a given instant and location.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SolarPosition {
    pub elevation_deg: f64,
    pub azimuth_deg: f64,
}

fn julian_date(t: DateTime<Utc>) -> f64 {
    // Standard low-precision solar-position formula (accurate to a fraction
    // of a degree — plenty for hourly PV forecasting).
    let year = t.year() as f64;
    let month = t.month() as f64;
    let day = t.day() as f64
        + t.hour() as f64 / 24.0
        + t.minute() as f64 / 1440.0
        + t.second() as f64 / 86400.0;
    let (y, m) = if month <= 2.0 {
        (year - 1.0, month + 12.0)
    } else {
        (year, month)
    };
    let a = (y / 100.0).floor();
    let b = 2.0 - a + (a / 4.0).floor();
    (365.25 * (y + 4716.0)).floor() + (30.6001 * (m + 1.0)).floor() + day + b - 1524.5
}

/// Solar elevation/azimuth at time `t` for a given geo position.
///
/// The elevation path is ported to TypeScript in `lab-ui/src/solarPosition.ts` so the
/// VTN Fleet charts can shade night. Accepted as a second copy (decision 2026-10-06); a
/// change to the maths here must be mirrored there, and both are pinned to the same
/// closed-form geometry by their tests.
pub fn solar_position(pos: &GeoPosition, t: DateTime<Utc>) -> SolarPosition {
    let n = julian_date(t) - 2451545.0;
    let l = 280.460 + 0.9856474 * n;
    let g = (357.528 + 0.9856003 * n).to_radians();
    let lambda_sun = l + 1.915 * g.sin() + 0.020 * (2.0 * g).sin();
    let epsilon = (23.439 - 0.0000004 * n).to_radians();
    let lambda_rad = lambda_sun.to_radians();
    let lat_rad = pos.latitude_deg.to_radians();

    let alpha = (epsilon.cos() * lambda_rad.sin()).atan2(lambda_rad.cos());
    let delta = (epsilon.sin() * lambda_rad.sin()).asin();
    let theta = ((280.46061837 + 360.98564736629 * n + pos.longitude_deg) % 360.0).to_radians();
    let h_angle = theta - alpha;

    let elevation = (lat_rad.sin() * delta.sin() + lat_rad.cos() * delta.cos() * h_angle.cos())
        .asin()
        .to_degrees();
    let azimuth_raw =
        (-h_angle.sin()).atan2(delta.tan() * lat_rad.cos() - lat_rad.sin() * h_angle.cos());
    let azimuth = azimuth_raw.to_degrees();
    let azimuth = if azimuth < 0.0 {
        azimuth + 360.0
    } else {
        azimuth
    };

    SolarPosition {
        elevation_deg: elevation,
        azimuth_deg: azimuth,
    }
}

/// Kasten-Young air mass from solar elevation (dimensionless; large near
/// the horizon, ~1.0 at zenith). Callers must gate on elevation > 0.
fn air_mass(elevation_deg: f64) -> f64 {
    1.0 / (elevation_deg.to_radians().sin() + 0.50572 * (6.07995 + elevation_deg).powf(-1.6364))
}

/// Empirical diffuse-fraction curve (0..~0.27), from zenith angle.
fn diffuse_fraction(elevation_deg: f64) -> f64 {
    let zenith_deg = 90.0 - elevation_deg;
    0.271 - 0.294 * (-0.036 * zenith_deg).exp()
}

/// Clear-sky irradiance at one sun position: direct normal (`dni`), diffuse horizontal (`dhi`) and their
/// global horizontal sum (`ghi`). All 0 with the sun at or below the horizon.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ClearSky {
    pub dni_w_m2: f64,
    pub dhi_w_m2: f64,
    pub ghi_w_m2: f64,
}

/// The clear-sky model: direct-beam transmittance `exp(−0.21 · air mass)` of the solar constant, plus an
/// isotropic-on-zenith diffuse term.
pub fn clear_sky(sun: &SolarPosition) -> ClearSky {
    if sun.elevation_deg <= 0.0 {
        return ClearSky {
            dni_w_m2: 0.0,
            dhi_w_m2: 0.0,
            ghi_w_m2: 0.0,
        };
    }
    const I0_W_M2: f64 = 1361.0; // extraterrestrial solar constant
    const K: f64 = 0.21; // atmospheric attenuation coefficient
    let sin_elev = sun.elevation_deg.to_radians().sin();
    let dni_w_m2 = I0_W_M2 * (-K * air_mass(sun.elevation_deg)).exp();
    let dhi_w_m2 = I0_W_M2 * diffuse_fraction(sun.elevation_deg) * sin_elev;
    ClearSky {
        dni_w_m2,
        dhi_w_m2,
        ghi_w_m2: dni_w_m2 * sin_elev + dhi_w_m2,
    }
}

/// Clear-sky Global Horizontal Irradiance at `pos` and `t`.
pub fn clear_sky_ghi_w_m2(pos: &GeoPosition, t: DateTime<Utc>) -> f64 {
    clear_sky(&solar_position(pos, t)).ghi_w_m2
}

/// One point of an hour: the sun and the clear-sky direct normal irradiance there.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HourPoint {
    pub sun: SolarPosition,
    pub dni_w_m2: f64,
}

/// An hour of clear sky, sampled at the middles of `points` equal steps of `[hour_start, +1 h)`.
#[derive(Debug, Clone, PartialEq)]
pub struct HourClearSky {
    pub points: Vec<HourPoint>,
    /// The hour's mean clear-sky GHI: what a supplier's hour-mean GHI is divided by for the clear-sky index.
    pub mean_ghi_w_m2: f64,
    /// The hour's mean clear-sky direct light on the horizontal.
    pub mean_direct_horizontal_w_m2: f64,
}

/// The one rule for "the clear sky of an hour": the mean over evenly spaced points at the middles of
/// their steps. The hour model and the far series both use it.
pub fn hour_clear_sky(pos: &GeoPosition, hour_start: DateTime<Utc>, points: u32) -> HourClearSky {
    let step_s = 3600.0 / f64::from(points);
    let mut out = HourClearSky {
        points: Vec::with_capacity(points as usize),
        mean_ghi_w_m2: 0.0,
        mean_direct_horizontal_w_m2: 0.0,
    };
    for i in 0..points {
        let offset_ms = ((f64::from(i) + 0.5) * step_s * 1000.0) as i64;
        let sun = solar_position(pos, hour_start + chrono::Duration::milliseconds(offset_ms));
        let cs = clear_sky(&sun);
        out.mean_ghi_w_m2 += cs.ghi_w_m2;
        out.mean_direct_horizontal_w_m2 +=
            cs.dni_w_m2 * sun.elevation_deg.to_radians().sin().max(0.0);
        out.points.push(HourPoint {
            sun,
            dni_w_m2: cs.dni_w_m2,
        });
    }
    out.mean_ghi_w_m2 /= f64::from(points);
    out.mean_direct_horizontal_w_m2 /= f64::from(points);
    out
}

/// One hour of the weather-sourced PV forecast — `pv_model::hour_ac_kw`'s mean over the hour starting at
/// `valid_at`, plus the snow-cover flag that produced it.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, TS)]
pub struct WeatherPvForecastSlot {
    pub valid_at: DateTime<Utc>,
    pub forecast_ac_kw: f64,
    pub snow_covered: bool,
    /// What the weather predicts for this hour with no snow on the panel: the reference the
    /// panel's real output is compared with to see whether it is covered (R-55).
    pub snow_free_ac_kw: f64,
    /// Whether the air this hour is cold enough for snow to lie: below `clear_threshold_c`, the exact
    /// complement of the melt condition in `PvSnowState::step`.
    pub snow_possible: bool,
}

/// Compute the full weather-sourced PV forecast series over a
/// `WeatherForecast`'s own horizon: one `WeatherPvForecastSlot` per sample.
/// The snow-cover trajectory folds forward through `forecast.samples` from
/// `initial_snow`: the PV asset's own observed state (`PvSnowState::observed`,
/// R-55), or `PvSnowState::default()` when there is no measurement to observe.
/// The forecast's first sample (normally `age_h=0`, the "fact" hour) can still
/// start coverage if it snowed within that hour.
///
/// This is the single source of truth for "how a `WeatherForecast` becomes a
/// PV forecast" — `GET /weather` (read-only diagnostic) and the live PV's weather input (via
/// `fresh_weather_pv_series`, R-50) call this same function rather than re-deriving the
/// transposition/snow-override loop.
pub fn weather_pv_forecast_series(
    params: &PvForecastParams,
    forecast: &WeatherForecast,
    initial_snow: PvSnowState,
) -> Vec<WeatherPvForecastSlot> {
    let snow_states = snow_coverage_trajectory(initial_snow, &params.snow, &forecast.samples);
    forecast
        .samples
        .iter()
        .zip(snow_states)
        .map(|(sample, snow_state)| WeatherPvForecastSlot {
            valid_at: sample.valid_at,
            forecast_ac_kw: hour_ac_kw(params, &forecast.location, sample, snow_state),
            snow_covered: snow_state.covered,
            snow_free_ac_kw: hour_ac_kw(params, &forecast.location, sample, PvSnowState::default()),
            snow_possible: sample.temperature_c < params.snow.clear_threshold_c,
        })
        .collect()
}

/// The full "should the PV trust this weather feed right now" decision, R-50's staleness
/// gate — `None` (the PV falls back to its own irradiance model) unless a `PvForecastParams`
/// config exists, a forecast has actually been received, AND that forecast is still fresh;
/// otherwise the `weather_pv_forecast_series`. Pure — the only I/O (fetching `latest()` from
/// `WeatherForecastPort`) happens in the caller, so this three-way decision is unit-testable
/// without a live port.
pub fn fresh_weather_pv_series(
    params: Option<&PvForecastParams>,
    forecast: Option<&WeatherForecast>,
    now: DateTime<Utc>,
    staleness_threshold: chrono::Duration,
    initial_snow: PvSnowState,
) -> Option<Vec<WeatherPvForecastSlot>> {
    let params = params?;
    let forecast = forecast?;
    if !forecast.is_fresh(now, staleness_threshold) {
        return None;
    }
    Some(weather_pv_forecast_series(params, forecast, initial_snow))
}

/// Align a `weather_pv_forecast_series` (hourly) onto an arbitrary plan slot
/// grid (which may be finer-grained near-term): each `slot_start` is linearly
/// interpolated between the two bracketing series entries by `valid_at` (a
/// continuous blend, not a step at whichever hourly sample happens to be
/// nearest). Times before the first sample or after the last clamp to that
/// sample's value — no extrapolation. Used by the planner's own PV input
/// (R-50) — the same series that feeds `GET /weather`, just resampled onto
/// the solver's slot boundaries instead of the raw forecast's own hourly
/// ones. Returns an all-zero vec if `series` is empty.
pub fn weather_pv_kw_for_slots(
    series: &[WeatherPvForecastSlot],
    slot_starts: &[DateTime<Utc>],
) -> Vec<f64> {
    if series.is_empty() {
        return vec![0.0; slot_starts.len()];
    }
    let mut sorted: Vec<&WeatherPvForecastSlot> = series.iter().collect();
    sorted.sort_by_key(|s| s.valid_at); // defensive — don't assume publisher order
    slot_starts
        .iter()
        .map(|t| interpolate_clamped(&sorted, *t, |s| s.valid_at, |s| s.forecast_ac_kw))
        .collect()
}

/// What the weather says about the panel at `t`, for `PvSnowState::observed`: the snow-free
/// output interpolated like the forecast itself, and whether the hour containing `t` is cold
/// enough for snow. `None` for an empty series.
pub fn weather_snow_reference_at(
    series: &[WeatherPvForecastSlot],
    t: DateTime<Utc>,
) -> Option<(f64, bool)> {
    let mut sorted: Vec<&WeatherPvForecastSlot> = series.iter().collect();
    sorted.sort_by_key(|s| s.valid_at);
    let first = sorted.first()?;
    let at = sorted
        .partition_point(|s| s.valid_at <= t)
        .saturating_sub(1);
    let possible = sorted.get(at).unwrap_or(first).snow_possible;
    Some((
        interpolate_clamped(&sorted, t, |s| s.valid_at, |s| s.snow_free_ac_kw),
        possible,
    ))
}

/// Linearly interpolate the `value` of the two `sorted` entries bracketing `t`. `sorted` must be
/// non-empty and ascending by `at`. Clamps to the first/last value outside the series' range. One
/// interpolation for every timed quantity of this crate (a PV slot's forecast and its snow-free twin,
/// the far forecast's clear-sky index and temperature).
pub(crate) fn interpolate_clamped<T>(
    sorted: &[T],
    t: DateTime<Utc>,
    at: impl Fn(&T) -> DateTime<Utc>,
    value: impl Fn(&T) -> f64,
) -> f64 {
    if t <= at(&sorted[0]) {
        return value(&sorted[0]);
    }
    let last = sorted.len() - 1;
    if t >= at(&sorted[last]) {
        return value(&sorted[last]);
    }
    let idx = sorted.partition_point(|s| at(s) <= t);
    let (a, b) = (&sorted[idx - 1], &sorted[idx]);
    let span_s = (at(b) - at(a)).num_seconds() as f64;
    let frac = (t - at(a)).num_seconds() as f64 / span_s;
    value(a) + (value(b) - value(a)) * frac
}

// ── PV generation ceiling: one definition, every consumer ────────────────────

/// Natural sin-model irradiance [0,1] at `ts`, with no user offset applied.
/// Domain-owned single copy — `assets::PvInverter` (infra) and
/// `controller::milp_planner::inputs` (application) previously each kept
/// their own mirrored implementation of this identical formula.
pub fn natural_irradiance_at(ts: DateTime<Utc>) -> f64 {
    let hour = ts.hour() as f64 + ts.minute() as f64 / 60.0;
    if (6.0..=18.0).contains(&hour) {
        let angle = std::f64::consts::PI * (hour - 6.0) / 12.0;
        angle.sin().max(0.0)
    } else {
        0.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::weather::WeatherForecastSample;
    use chrono::TimeZone;

    // Hometown, the site used throughout the design doc.
    const HOMETOWN: GeoPosition = GeoPosition {
        latitude_deg: 46.9480,
        longitude_deg: 7.4474,
    };

    #[test]
    fn solar_position_summer_solstice_noon_elevation_near_expected() {
        // 2026-06-21 ~11:41 UTC ≈ solar noon at this longitude.
        let t = Utc.with_ymd_and_hms(2026, 6, 21, 11, 41, 0).unwrap();
        let pos = solar_position(&HOMETOWN, t);
        // At 46.95°N on the summer solstice, solar noon elevation ≈ 90 - lat + 23.44 ≈ 66°.
        assert!(
            (pos.elevation_deg - 66.0).abs() < 3.0,
            "expected ~66°, got {}",
            pos.elevation_deg
        );
    }

    #[test]
    fn solar_position_winter_solstice_noon_elevation_near_expected() {
        let t = Utc.with_ymd_and_hms(2026, 12, 21, 11, 41, 0).unwrap();
        let pos = solar_position(&HOMETOWN, t);
        // ≈ 90 - lat - 23.44 ≈ 19°.
        assert!(
            (pos.elevation_deg - 19.0).abs() < 3.0,
            "expected ~19°, got {}",
            pos.elevation_deg
        );
    }

    #[test]
    fn solar_position_midnight_is_below_horizon() {
        let t = Utc.with_ymd_and_hms(2026, 6, 21, 23, 0, 0).unwrap();
        let pos = solar_position(&HOMETOWN, t);
        assert!(pos.elevation_deg < 0.0);
    }

    /// A south roof built the way a profile builds it, every model constant at its default.
    fn default_forecast_params() -> crate::pv_params::PvForecastParams {
        crate::pv_profile::WeatherPvConfig::from_yaml(
            "tilt_deg: 30.0\nazimuth_deg: 180.0\nrated_kwp: 10.0\n",
        )
        .unwrap()
        .to_params()
    }

    #[test]
    fn clear_sky_ghi_is_the_direct_beam_on_the_horizontal_plus_the_diffuse() {
        let sun = solar_position(
            &HOMETOWN,
            Utc.with_ymd_and_hms(2026, 6, 21, 11, 41, 0).unwrap(),
        );
        let cs = clear_sky(&sun);
        let sin = sun.elevation_deg.to_radians().sin();
        assert!((cs.ghi_w_m2 - (cs.dni_w_m2 * sin + cs.dhi_w_m2)).abs() < 1e-9);
        assert!(cs.ghi_w_m2 > 800.0, "{}", cs.ghi_w_m2);
        let night = clear_sky(&solar_position(
            &HOMETOWN,
            Utc.with_ymd_and_hms(2026, 6, 21, 23, 0, 0).unwrap(),
        ));
        assert_eq!(night.ghi_w_m2, 0.0);
    }

    #[test]
    fn hour_clear_sky_averages_points_at_the_middles_of_equal_steps() {
        let start = Utc.with_ymd_and_hms(2026, 6, 21, 8, 0, 0).unwrap();
        let hour = hour_clear_sky(&HOMETOWN, start, 2);
        assert_eq!(hour.points.len(), 2);
        let at = |min: i64| clear_sky_ghi_w_m2(&HOMETOWN, start + chrono::Duration::minutes(min));
        assert!((hour.mean_ghi_w_m2 - (at(15) + at(45)) / 2.0).abs() < 1e-9);
    }

    fn sample_at(
        ghi_w_m2: f64,
        temperature_c: f64,
        valid_at: DateTime<Utc>,
    ) -> WeatherForecastSample {
        WeatherForecastSample {
            valid_at,
            age_h: 1,
            temperature_c,
            ghi_w_m2,
            wind_speed_kmh: None,
            rain_prob_pct: None,
            new_snowfall_cm: None,
            sky_condition: None,
            irradiance_variability: None,
        }
    }

    // ── weather_pv_forecast_series ───────────────────────────────────────────

    fn make_forecast(samples: Vec<WeatherForecastSample>) -> WeatherForecast {
        let fetched_at = samples[0].valid_at;
        WeatherForecast {
            source_id: "test".into(),
            location: HOMETOWN,
            fetched_at,
            samples,
        }
    }

    #[test]
    fn weather_pv_forecast_series_length_matches_samples() {
        let params = default_forecast_params();
        let t0 = Utc.with_ymd_and_hms(2026, 6, 21, 6, 0, 0).unwrap();
        let samples = vec![
            sample_at(200.0, 15.0, t0),
            sample_at(400.0, 17.0, t0 + chrono::Duration::hours(1)),
            sample_at(600.0, 19.0, t0 + chrono::Duration::hours(2)),
        ];
        let forecast = make_forecast(samples.clone());
        let series = weather_pv_forecast_series(&params, &forecast, PvSnowState::default());
        assert_eq!(series.len(), samples.len());
        for (slot, sample) in series.iter().zip(&samples) {
            assert_eq!(slot.valid_at, sample.valid_at);
        }
    }

    #[test]
    fn weather_pv_forecast_series_snow_covered_matches_direct_trajectory() {
        let params = default_forecast_params();
        let t0 = Utc.with_ymd_and_hms(2026, 1, 1, 6, 0, 0).unwrap();
        let mut snowy = sample_at(300.0, -3.0, t0);
        snowy.new_snowfall_cm = Some(2.0); // above the default trigger
        let cold = sample_at(300.0, -2.0, t0 + chrono::Duration::hours(1));
        let samples = vec![snowy, cold];
        let forecast = make_forecast(samples.clone());

        let series = weather_pv_forecast_series(&params, &forecast, PvSnowState::default());
        let expected_states = crate::pv_snow::snow_coverage_trajectory(
            PvSnowState::default(),
            &params.snow,
            &samples,
        );
        for (slot, expected) in series.iter().zip(&expected_states) {
            assert_eq!(slot.snow_covered, expected.covered);
        }
        assert!(series[0].snow_covered, "fresh snowfall should cover slot 0");
    }

    #[test]
    fn weather_pv_forecast_series_kw_matches_the_hour_model_at_the_forecast_location() {
        let params = default_forecast_params();
        let t0 = Utc.with_ymd_and_hms(2026, 6, 21, 11, 0, 0).unwrap();
        let samples = vec![sample_at(500.0, 20.0, t0)];
        let forecast = make_forecast(samples.clone());

        let series = weather_pv_forecast_series(&params, &forecast, PvSnowState::default());
        let direct = crate::pv_model::hour_ac_kw(
            &params,
            &forecast.location,
            &samples[0],
            PvSnowState::default(),
        );
        assert!((series[0].forecast_ac_kw - direct).abs() < 1e-9);
    }

    #[test]
    fn weather_pv_forecast_series_places_the_sun_at_the_forecasts_location() {
        // The same morning hour 30 deg further east has the sun higher: the series must follow the
        // forecast's location, as the array parameters carry none.
        let params = default_forecast_params();
        let t0 = Utc.with_ymd_and_hms(2026, 6, 21, 5, 0, 0).unwrap();
        let here = make_forecast(vec![sample_at(300.0, 15.0, t0)]);
        let east = WeatherForecast {
            location: GeoPosition {
                longitude_deg: HOMETOWN.longitude_deg + 30.0,
                ..HOMETOWN
            },
            ..here.clone()
        };
        let kw = |f: &WeatherForecast| {
            weather_pv_forecast_series(&params, f, PvSnowState::default())[0].forecast_ac_kw
        };
        assert!(kw(&east) != kw(&here), "{} vs {}", kw(&east), kw(&here));
    }

    #[test]
    fn a_panel_observed_covered_stays_covered_through_a_sunny_cold_forecast() {
        // R-55: no snowfall in the forecast, but the panel is covered NOW (observed), and the air
        // stays below the melt threshold: the forecast must not promise sun the panel cannot use.
        let params = default_forecast_params();
        let t0 = Utc.with_ymd_and_hms(2026, 1, 15, 9, 0, 0).unwrap();
        let samples: Vec<_> = (0..3)
            .map(|h| sample_at(500.0, -3.0, t0 + chrono::Duration::hours(h)))
            .collect();
        let forecast = make_forecast(samples);

        let guessed = weather_pv_forecast_series(&params, &forecast, PvSnowState::default());
        let observed =
            weather_pv_forecast_series(&params, &forecast, PvSnowState { covered: true });
        assert!(guessed
            .iter()
            .all(|s| !s.snow_covered && s.forecast_ac_kw > 0.0));
        assert!(observed.iter().all(|s| s.snow_covered));
        assert!(observed.iter().all(|s| s.forecast_ac_kw < 1e-9));
        // the snow-free reference is untouched by the snow state
        for (a, b) in guessed.iter().zip(&observed) {
            assert!((a.snow_free_ac_kw - b.snow_free_ac_kw).abs() < 1e-12);
            assert!(a.snow_free_ac_kw > 0.0);
        }
    }

    #[test]
    fn an_observed_covered_panel_still_clears_when_the_forecast_warms_up() {
        let params = default_forecast_params();
        let t0 = Utc.with_ymd_and_hms(2026, 1, 15, 9, 0, 0).unwrap();
        let samples = vec![
            sample_at(500.0, -3.0, t0),
            sample_at(500.0, 3.0, t0 + chrono::Duration::hours(1)), // above the 1.5 degC melt
        ];
        let series = weather_pv_forecast_series(
            &params,
            &make_forecast(samples),
            PvSnowState { covered: true },
        );
        assert!(series[0].snow_covered);
        assert!(!series[1].snow_covered);
        assert!(series[1].forecast_ac_kw > 0.0);
    }

    #[test]
    fn weather_snow_reference_interpolates_snow_free_power_and_reads_the_hours_temperature() {
        let t0 = Utc.with_ymd_and_hms(2026, 1, 15, 9, 0, 0).unwrap();
        let slot = |h: i64, kw: f64, possible: bool| WeatherPvForecastSlot {
            valid_at: t0 + chrono::Duration::hours(h),
            forecast_ac_kw: 0.0,
            snow_covered: true,
            snow_free_ac_kw: kw,
            snow_possible: possible,
        };
        let series = vec![slot(0, 1.0, true), slot(1, 3.0, false)];
        let (kw, possible) =
            weather_snow_reference_at(&series, t0 + chrono::Duration::minutes(30)).unwrap();
        assert!((kw - 2.0).abs() < 1e-9);
        assert!(
            possible,
            "the hour containing t is the one that started at t0"
        );
        assert_eq!(weather_snow_reference_at(&[], t0), None);
    }

    // ── weather_pv_kw_for_slots ───────────────────────────────────────────────

    fn two_sample_series(t0: DateTime<Utc>) -> Vec<WeatherPvForecastSlot> {
        vec![
            WeatherPvForecastSlot {
                valid_at: t0,
                forecast_ac_kw: 1.0,
                snow_covered: false,
                snow_free_ac_kw: 1.0,
                snow_possible: false,
            },
            WeatherPvForecastSlot {
                valid_at: t0 + chrono::Duration::hours(1),
                forecast_ac_kw: 2.0,
                snow_covered: false,
                snow_free_ac_kw: 2.0,
                snow_possible: false,
            },
        ]
    }

    #[test]
    fn weather_pv_kw_for_slots_exact_sample_returns_exact_value() {
        let t0 = Utc.with_ymd_and_hms(2026, 6, 21, 6, 0, 0).unwrap();
        let series = two_sample_series(t0);
        let kw = weather_pv_kw_for_slots(&series, &[t0, t0 + chrono::Duration::hours(1)]);
        assert_eq!(kw, vec![1.0, 2.0]);
    }

    #[test]
    fn weather_pv_kw_for_slots_interpolates_linearly_between_samples() {
        let t0 = Utc.with_ymd_and_hms(2026, 6, 21, 6, 0, 0).unwrap();
        let series = two_sample_series(t0);
        // A finer-grained slot grid within the same hour: 15-min steps.
        let slot_starts: Vec<_> = (0..5)
            .map(|i| t0 + chrono::Duration::minutes(15 * i))
            .collect();
        let kw = weather_pv_kw_for_slots(&series, &slot_starts);
        assert_eq!(kw.len(), 5);
        assert!((kw[0] - 1.0).abs() < 1e-9, "at t0: {}", kw[0]);
        assert!(
            (kw[1] - 1.25).abs() < 1e-9,
            "at t0+15min (1/4 of the way): {}",
            kw[1]
        );
        assert!(
            (kw[2] - 1.5).abs() < 1e-9,
            "at the midpoint, expected the arithmetic mean: {}",
            kw[2]
        );
        assert!(
            (kw[3] - 1.75).abs() < 1e-9,
            "at t0+45min (3/4 of the way): {}",
            kw[3]
        );
        assert!((kw[4] - 2.0).abs() < 1e-9, "at t0+1h: {}", kw[4]);
    }

    #[test]
    fn weather_pv_kw_for_slots_clamps_outside_series_range() {
        let t0 = Utc.with_ymd_and_hms(2026, 6, 21, 6, 0, 0).unwrap();
        let series = two_sample_series(t0);
        let before = t0 - chrono::Duration::hours(1);
        let after = t0 + chrono::Duration::hours(5);
        let kw = weather_pv_kw_for_slots(&series, &[before, after]);
        assert_eq!(kw, vec![1.0, 2.0], "must clamp, not extrapolate");
    }

    #[test]
    fn weather_pv_kw_for_slots_single_sample_series_is_constant() {
        let t0 = Utc.with_ymd_and_hms(2026, 6, 21, 6, 0, 0).unwrap();
        let series = vec![WeatherPvForecastSlot {
            valid_at: t0,
            forecast_ac_kw: 3.0,
            snow_covered: false,
            snow_free_ac_kw: 3.0,
            snow_possible: false,
        }];
        let kw = weather_pv_kw_for_slots(
            &series,
            &[
                t0 - chrono::Duration::hours(1),
                t0,
                t0 + chrono::Duration::hours(1),
            ],
        );
        assert_eq!(kw, vec![3.0, 3.0, 3.0]);
    }

    #[test]
    fn weather_pv_kw_for_slots_empty_series_returns_all_zero() {
        let t0 = Utc.with_ymd_and_hms(2026, 6, 21, 6, 0, 0).unwrap();
        let kw = weather_pv_kw_for_slots(&[], &[t0, t0 + chrono::Duration::hours(1)]);
        assert_eq!(kw, vec![0.0, 0.0]);
    }

    // ── fresh_weather_pv_series — the R-50 staleness-gate cases ──────────────

    #[test]
    fn fresh_weather_pv_series_fresh_forecast_and_config_is_used() {
        let t0 = Utc.with_ymd_and_hms(2026, 6, 21, 11, 0, 0).unwrap();
        let params = default_forecast_params();
        let forecast = make_forecast(vec![sample_at(500.0, 20.0, t0)]);
        let now = t0; // fetched_at == now → fresh
        let result = fresh_weather_pv_series(
            Some(&params),
            Some(&forecast),
            now,
            chrono::Duration::hours(2),
            PvSnowState::default(),
        );
        assert!(result.is_some(), "fresh forecast + config must be used");
        assert!(weather_pv_kw_for_slots(&result.unwrap(), &[t0])[0] > 0.0);
    }

    #[test]
    fn fresh_weather_pv_series_stale_forecast_falls_back() {
        let t0 = Utc.with_ymd_and_hms(2026, 6, 21, 11, 0, 0).unwrap();
        let params = default_forecast_params();
        let forecast = make_forecast(vec![sample_at(500.0, 20.0, t0)]);
        let now = t0 + chrono::Duration::hours(3); // 3h old, past the 2h threshold
        let result = fresh_weather_pv_series(
            Some(&params),
            Some(&forecast),
            now,
            chrono::Duration::hours(2),
            PvSnowState::default(),
        );
        assert!(result.is_none(), "stale forecast must fall back to None");
    }

    #[test]
    fn fresh_weather_pv_series_no_config_falls_back() {
        let t0 = Utc.with_ymd_and_hms(2026, 6, 21, 11, 0, 0).unwrap();
        let forecast = make_forecast(vec![sample_at(500.0, 20.0, t0)]);
        let result = fresh_weather_pv_series(
            None,
            Some(&forecast),
            t0,
            chrono::Duration::hours(2),
            PvSnowState::default(),
        );
        assert!(
            result.is_none(),
            "no PvForecastParams config must fall back to None"
        );
    }

    #[test]
    fn fresh_weather_pv_series_no_forecast_received_falls_back() {
        let t0 = Utc.with_ymd_and_hms(2026, 6, 21, 11, 0, 0).unwrap();
        let params = default_forecast_params();
        let result = fresh_weather_pv_series(
            Some(&params),
            None,
            t0,
            chrono::Duration::hours(2),
            PvSnowState::default(),
        );
        assert!(
            result.is_none(),
            "no forecast ever received must fall back to None"
        );
    }
}
