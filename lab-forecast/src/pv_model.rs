//! The PV hour model: one hour of a weather forecast to the mean AC power of one array
//! (`docs/architecture/weather_forecast.md`, "PV model"). Fitted to the site by `experiments/pv_fit`,
//! which evaluates this very function through the `pv_model_eval` binary.
//!
//! Owns: the hour's irradiance split (clear-sky index and sky condition to a direct share), its
//! transposition onto the panel with the terrain horizon, the cell temperature, the AC result, and the
//! location guard (how far a forecast's location is from the one the constants were fitted at). Reads:
//! the array parameters, the forecast location and one sample, all handed in. Must never: read a clock,
//! a file or the profile, or compute the sun itself (`solar` does).

use chrono::{DateTime, Datelike, Utc};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::pv_params::{
    PvArrayGeometry, PvForecastParams, PvHorizon, HORIZON_BANDS, HORIZON_STEP_DEG,
};
use crate::pv_snow::PvSnowState;
use crate::solar::{hour_clear_sky, HourClearSky, SolarPosition};
use crate::weather::{GeoPosition, WeatherForecastSample};

/// The `model_version` of a PV series summed over arrays that run on `fits` (their fit names,
/// `pv_profile::WeatherPvConfig::fit_name`): the one fit, or the distinct fits sorted and joined by
/// `+`; the defaults' fit when there is none. The model is named by the fit, not by the code: the
/// formula is the same for every fit, the constants are not.
pub fn model_version(fits: &[&str]) -> String {
    let mut names: Vec<&str> = fits.to_vec();
    names.sort_unstable();
    names.dedup();
    if names.is_empty() {
        crate::pv_profile::DEFAULT_FIT.to_string()
    } else {
        names.join("+")
    }
}
/// Points per hour: the middles of 5-minute steps.
pub const POINTS_PER_HOUR: u32 = 12;
/// Below this mean clear-sky GHI an hour has no usable clear-sky index: all its light counts as diffuse.
const MIN_CLEAR_SKY_GHI_W_M2: f64 = 5.0;
/// The clear-sky index is clamped to this (thin-cloud enhancement and the clear-sky model's error, no
/// more); the far series clamps its interpolated index the same way.
pub const MAX_CLEAR_SKY_INDEX: f64 = 1.5;
/// The direct horizontal light may exceed the clear-sky model's by this factor (thin-cloud enhancement,
/// and the clear-sky model's own error), no more.
const MAX_DIRECT_OVER_CLEAR_SKY: f64 = 1.2;
/// ASHRAE incidence-angle modifier.
const IAM_B0: f64 = 0.05;
/// Faiman cell temperature: `T_cell = T_air + POA / (U0 + U1 · wind)`.
const FAIMAN_U0_W_M2_K: f64 = 25.0;
const FAIMAN_U1_W_S_M3_K: f64 = 6.84;
/// The wind assumed when a sample has none.
const DEFAULT_WIND_M_S: f64 = 1.0;
const KMH_PER_M_S: f64 = 3.6;
const STC_CELL_C: f64 = 25.0;
/// Mid-January, the day the near obstacles pass `transmittance_winter`; mid-July passes `_summer`.
const LEAF_MIN_DAY: f64 = 15.0;
const DAYS_PER_YEAR: f64 = 365.25;

/// Mean AC power (kW) of one array over the hour `[sample.valid_at, valid_at + 1 h)`, the hour the
/// sample's values are means of. The sun is placed at `location`, the forecast's own. Snow cover
/// overrides the result last.
pub fn hour_ac_kw(
    params: &PvForecastParams,
    location: &GeoPosition,
    sample: &WeatherForecastSample,
    snow: PvSnowState,
) -> f64 {
    let hour = hour_clear_sky(location, sample.valid_at, POINTS_PER_HOUR);
    hour_ac_kw_under(params, &hour, sample, snow)
}

/// `hour_ac_kw` for an hour whose clear sky is already known: `hour` must be
/// `hour_clear_sky(location, sample.valid_at, POINTS_PER_HOUR)`. The fitter evaluates thousands of
/// constant sets on one set of hours and computes their sun once.
pub fn hour_ac_kw_under(
    params: &PvForecastParams,
    hour: &HourClearSky,
    sample: &WeatherForecastSample,
    snow: PvSnowState,
) -> f64 {
    let kw = snow_free_hour_ac_kw(params, hour, sample);
    if snow.covered {
        kw * params.snow.covered_output_fraction
    } else {
        kw
    }
}

fn snow_free_hour_ac_kw(
    params: &PvForecastParams,
    hour: &HourClearSky,
    sample: &WeatherForecastSample,
) -> f64 {
    let ghi = sample.ghi_w_m2.max(0.0);
    if ghi <= 0.0 || hour.mean_ghi_w_m2 <= 0.0 {
        return 0.0;
    }
    let m = &params.model;
    let kt = if hour.mean_ghi_w_m2 < MIN_CLEAR_SKY_GHI_W_M2 {
        0.0
    } else {
        (ghi / hour.mean_ghi_w_m2).clamp(0.0, MAX_CLEAR_SKY_INDEX)
    };
    let share = m.direct_share.for_condition(sample.sky_condition)
        / (1.0 + (-(kt - m.kt_mid) / m.kt_width).exp());
    let direct_horizontal =
        (ghi * share).min(MAX_DIRECT_OVER_CLEAR_SKY * hour.mean_direct_horizontal_w_m2);
    let diffuse_horizontal = ghi - direct_horizontal;
    // The hour's direct light, spread over its points like the clear-sky direct beam.
    let beam_scale = if hour.mean_direct_horizontal_w_m2 > 1.0 {
        direct_horizontal / hour.mean_direct_horizontal_w_m2
    } else {
        0.0
    };
    let tilt = params.geometry.tilt_deg.to_radians();
    let sky = diffuse_horizontal * m.sky_diffuse_factor * (1.0 + tilt.cos()) / 2.0;
    let ground = ghi * m.albedo * (1.0 - tilt.cos()) / 2.0;
    let leaf = leaf_season(sample.valid_at);
    let wind_m_s = sample
        .wind_speed_kmh
        .map(|w| w.max(0.0) / KMH_PER_M_S)
        .unwrap_or(DEFAULT_WIND_M_S);
    let gain_kw_per_w_m2 = params.rated_kwp * params.performance_ratio / 1000.0;

    let total: f64 = hour
        .points
        .iter()
        .map(|p| {
            if p.sun.elevation_deg <= 0.0 {
                return 0.0;
            }
            let cos_aoi = incidence_cos(&p.sun, &params.geometry);
            let direct = beam_scale
                * p.dni_w_m2
                * cos_aoi
                * incidence_modifier(cos_aoi)
                * sunlit_share(params.horizon.as_ref(), &p.sun, leaf);
            let poa = direct + sky + ground;
            let cell_c =
                sample.temperature_c + poa / (FAIMAN_U0_W_M2_K + FAIMAN_U1_W_S_M3_K * wind_m_s);
            let derate =
                (1.0 + params.temp_coeff_pct_per_c / 100.0 * (cell_c - STC_CELL_C)).max(0.0);
            let kw = gain_kw_per_w_m2 * poa * derate;
            params
                .ac_limit_kw
                .map_or(kw, |limit| kw.min(limit))
                .max(0.0)
        })
        .sum();
    total / hour.points.len() as f64
}

/// Cosine of the angle between the sun and the panel normal, 0 when the sun is behind the panel.
fn incidence_cos(sun: &SolarPosition, panel: &PvArrayGeometry) -> f64 {
    let zenith = (90.0 - sun.elevation_deg).to_radians();
    let tilt = panel.tilt_deg.to_radians();
    let cos = zenith.cos() * tilt.cos()
        + zenith.sin() * tilt.sin() * (sun.azimuth_deg - panel.azimuth_deg).to_radians().cos();
    cos.max(0.0)
}

/// Share of direct light the glass lets in at this incidence (ASHRAE).
fn incidence_modifier(cos_aoi: f64) -> f64 {
    (1.0 - IAM_B0 * (1.0 / cos_aoi.max(0.05) - 1.0)).clamp(0.0, 1.0)
}

/// 0 in mid-January, 1 in mid-July, a cosine between.
fn leaf_season(t: DateTime<Utc>) -> f64 {
    let day = f64::from(t.ordinal());
    0.5 - 0.5 * (2.0 * std::f64::consts::PI * (day - LEAF_MIN_DAY) / DAYS_PER_YEAR).cos()
}

/// Share of the direct light that reaches the panel field past the horizon: 1 with no horizon.
fn sunlit_share(horizon: Option<&PvHorizon>, sun: &SolarPosition, leaf: f64) -> f64 {
    let Some(h) = horizon else {
        return 1.0;
    };
    let az = sun.azimuth_deg.rem_euclid(360.0);
    let band = h.bands[((az / HORIZON_STEP_DEG) as usize).min(HORIZON_BANDS - 1)];
    let sunlit = if sun.elevation_deg >= band.high_deg {
        1.0
    } else if sun.elevation_deg <= band.low_deg {
        0.0
    } else {
        (sun.elevation_deg - band.low_deg) / (band.high_deg - band.low_deg)
    };
    match h.near_obstacles {
        Some(n) if in_sector(az, n.from_azimuth_deg, n.to_azimuth_deg) => {
            let pass =
                n.transmittance_winter + (n.transmittance_summer - n.transmittance_winter) * leaf;
            sunlit + (1.0 - sunlit) * pass.clamp(0.0, 1.0)
        }
        _ => sunlit,
    }
}

/// Whether `az` lies in the sector from `from` clockwise to `to` (a sector may wrap through north).
fn in_sector(az: f64, from: f64, to: f64) -> bool {
    let (from, to) = (from.rem_euclid(360.0), to.rem_euclid(360.0));
    if from <= to {
        (from..=to).contains(&az)
    } else {
        az >= from || az <= to
    }
}

/// A forecast location further than this from the reference counts as moved.
pub const LOCATION_GUARD_KM: f64 = 1.0;
const EARTH_RADIUS_KM: f64 = 6371.0;

/// How a forecast's location relates to the position the array constants were fitted at.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, TS)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum LocationGuard {
    /// The host declares no reference position.
    NoReference,
    Within {
        distance_km: f64,
    },
    Moved {
        distance_km: f64,
    },
}

/// The location guard: `Moved` when the forecast's location is more than `LOCATION_GUARD_KM` from the
/// reference. The forecast is computed in every case; this only says whether to trust its geometry.
pub fn location_guard(reference: Option<&GeoPosition>, forecast: &GeoPosition) -> LocationGuard {
    let Some(r) = reference else {
        return LocationGuard::NoReference;
    };
    let distance_km = great_circle_km(r, forecast);
    if distance_km > LOCATION_GUARD_KM {
        LocationGuard::Moved { distance_km }
    } else {
        LocationGuard::Within { distance_km }
    }
}

impl LocationGuard {
    /// Whether two guard states are the same state (`Within` at 0.2 km and at 0.3 km are): a log line
    /// is written once per state change, not once per forecast.
    pub fn same_state(&self, other: &LocationGuard) -> bool {
        std::mem::discriminant(self) == std::mem::discriminant(other)
    }
}

/// The environment variables of the guard's reference: the position the array constants were fitted at.
/// Set on the host only (`VEN/.env`, gitignored), never in a repo file.
pub const REFERENCE_LAT_ENV: &str = "PV_FIT_REFERENCE_LAT_DEG";
pub const REFERENCE_LON_ENV: &str = "PV_FIT_REFERENCE_LON_DEG";

/// The guard's reference from a variable lookup (the process environment, or a map in a test): `None`
/// when neither is set, an error naming the variable when only one is set or a value is not a position.
pub fn location_reference_from_lookup(
    get: &dyn Fn(&str) -> Option<String>,
) -> Result<Option<GeoPosition>, String> {
    let read = |name: &str, limit: f64| -> Result<Option<f64>, String> {
        match get(name).filter(|v| !v.trim().is_empty()) {
            None => Ok(None),
            Some(v) => v
                .trim()
                .parse::<f64>()
                .ok()
                .filter(|x| x.abs() <= limit)
                .map(Some)
                .ok_or_else(|| format!("{name} must be degrees within ±{limit}, got '{v}'")),
        }
    };
    match (
        read(REFERENCE_LAT_ENV, 90.0)?,
        read(REFERENCE_LON_ENV, 180.0)?,
    ) {
        (None, None) => Ok(None),
        (Some(latitude_deg), Some(longitude_deg)) => Ok(Some(GeoPosition {
            latitude_deg,
            longitude_deg,
        })),
        (Some(_), None) => Err(format!(
            "{REFERENCE_LAT_ENV} is set but {REFERENCE_LON_ENV} is not"
        )),
        (None, Some(_)) => Err(format!(
            "{REFERENCE_LON_ENV} is set but {REFERENCE_LAT_ENV} is not"
        )),
    }
}

/// Haversine distance.
fn great_circle_km(a: &GeoPosition, b: &GeoPosition) -> f64 {
    let (la, lb) = (a.latitude_deg.to_radians(), b.latitude_deg.to_radians());
    let dlat = lb - la;
    let dlon = (b.longitude_deg - a.longitude_deg).to_radians();
    let h = (dlat / 2.0).sin().powi(2) + la.cos() * lb.cos() * (dlon / 2.0).sin().powi(2);
    2.0 * EARTH_RADIUS_KM * h.sqrt().asin()
}

#[cfg(test)]
#[path = "pv_model_tests.rs"]
mod tests;
