//! The PV transform: a caller's weather hours in, the live PV model's site PV out, over MQTT request/reply
//! (`docs/architecture/forecast_publication.md`, "PV transform"; contract v2 agreed with the home
//! coordinator). The forecaster answers with it; the fitter's `pv_model_eval` reads the same hour shape.
//!
//! Owns: the wire types, the request's validation, the conversion of one requested hour into a
//! `WeatherForecastSample` (sky condition before SRF symbol), and the constants id. Reads: what is handed
//! in. Must never: compute PV itself (that is `solar::weather_pv_forecast_series`), read a clock or open a
//! socket.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::pv_model::LocationGuard;
use crate::pv_params::PvForecastParams;
use crate::pv_snow::PvSnowState;
use crate::solar::weather_pv_forecast_series;
use crate::srf_symbol::sky_condition_from_srf_symbol;
use crate::weather::{GeoPosition, SkyCondition, WeatherForecast, WeatherForecastSample};

/// The contract version this forecaster speaks (`v` of request and reply).
pub const PV_TRANSFORM_VERSION: u32 = 2;
/// The longest series one request may carry.
pub const PV_TRANSFORM_MAX_HOURS: usize = 72;

/// One request, as published on the request topic.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct PvTransformRequest {
    pub v: u32,
    pub request_id: String,
    pub reply_to: String,
    /// When the caller's forecast run was issued; carried for the caller's own bookkeeping.
    #[serde(default)]
    pub issued_at: Option<DateTime<Utc>>,
    pub series: Vec<PvTransformHour>,
}

/// One requested hour. `ghi_w_m2` and `temperature_c` are required for a PV value; the rest is optional.
#[derive(Debug, Clone, PartialEq, Default, Deserialize)]
pub struct PvTransformHour {
    /// The hour's start (UTC); the irradiance is the mean over the hour.
    pub valid_at: DateTime<Utc>,
    #[serde(default)]
    pub ghi_w_m2: Option<f64>,
    #[serde(default)]
    pub temperature_c: Option<f64>,
    /// The shared vocabulary; wins over `symbol_id` when both are present.
    #[serde(default)]
    pub sky_condition: Option<SkyCondition>,
    /// SRF's raw weather symbol (negative = night variant), for callers that hold only the code. A number;
    /// an integral float such as `3.0` is accepted.
    #[serde(default)]
    pub symbol_id: Option<f64>,
    #[serde(default)]
    pub wind_speed_kmh: Option<f64>,
    #[serde(default)]
    pub new_snowfall_cm: Option<f64>,
}

impl PvTransformHour {
    /// The hour as a forecast sample, or `None` when it has no irradiance or temperature (its PV is null).
    pub fn sample(&self) -> Option<WeatherForecastSample> {
        Some(WeatherForecastSample {
            valid_at: self.valid_at,
            age_h: 0,
            temperature_c: self.temperature_c?,
            ghi_w_m2: self.ghi_w_m2?,
            wind_speed_kmh: self.wind_speed_kmh,
            rain_prob_pct: None,
            new_snowfall_cm: self.new_snowfall_cm,
            sky_condition: self.sky_condition.or_else(|| {
                self.symbol_id
                    .map(|s| sky_condition_from_srf_symbol(s as i64))
            }),
            irradiance_variability: None,
        })
    }
}

/// Why a request was answered with an error.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PvTransformError {
    BadRequest,
    TooLarge,
    /// No live weather message has arrived yet, so the sun's position is unknown: retry later.
    NotReady,
    Internal,
}

/// One answered hour. `kw` is the site's mean AC power over the hour; null when the hour had no input.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PvTransformSlot {
    pub valid_at: DateTime<Utc>,
    pub kw: Option<f64>,
    pub snow_possible: Option<bool>,
}

/// The reply, published on the request's `reply_to`.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(untagged)]
pub enum PvTransformReply {
    Answer {
        v: u32,
        request_id: String,
        model_version: String,
        constants_id: String,
        location_guard: LocationGuard,
        series: Vec<PvTransformSlot>,
    },
    Error {
        v: u32,
        request_id: String,
        error: PvTransformError,
        detail: String,
    },
}

impl PvTransformReply {
    pub fn error(request_id: &str, error: PvTransformError, detail: impl Into<String>) -> Self {
        PvTransformReply::Error {
            v: PV_TRANSFORM_VERSION,
            request_id: request_id.to_string(),
            error,
            detail: detail.into(),
        }
    }
}

/// A request that is not computed: either it cannot be answered at all (no usable `reply_to`), or it is
/// answered with an error on its `reply_to`.
#[derive(Debug, Clone, PartialEq)]
pub enum PvTransformRefusal {
    /// Logged only: without an id and an own reply topic there is nowhere to answer.
    Unanswerable(String),
    Answer {
        reply_to: String,
        /// Boxed: a reply is large beside the `Unanswerable` reason.
        reply: Box<PvTransformReply>,
    },
}

#[derive(Deserialize)]
struct Envelope {
    request_id: String,
    reply_to: String,
}

/// Read a request. `reply_prefix` is the only topic tree replies may go to
/// (`feed_topics::pv_transform_reply_prefix`).
pub fn parse_pv_transform_request(
    payload: &[u8],
    reply_prefix: &str,
) -> Result<PvTransformRequest, PvTransformRefusal> {
    let envelope: Envelope = serde_json::from_slice(payload).map_err(|e| {
        PvTransformRefusal::Unanswerable(format!("no request_id and reply_to: {e}"))
    })?;
    let reply_to_is_ours = envelope
        .reply_to
        .strip_prefix(reply_prefix)
        .is_some_and(|rest| !rest.is_empty() && !rest.contains(['+', '#']));
    if !reply_to_is_ours {
        return Err(PvTransformRefusal::Unanswerable(format!(
            "reply_to '{}' is not under '{reply_prefix}'",
            envelope.reply_to
        )));
    }
    let refuse = |error, detail: String| PvTransformRefusal::Answer {
        reply_to: envelope.reply_to.clone(),
        reply: Box::new(PvTransformReply::error(&envelope.request_id, error, detail)),
    };
    let request: PvTransformRequest = serde_json::from_slice(payload)
        .map_err(|e| refuse(PvTransformError::BadRequest, e.to_string()))?;
    if request.v != PV_TRANSFORM_VERSION {
        return Err(refuse(
            PvTransformError::BadRequest,
            format!("v {} is not {PV_TRANSFORM_VERSION}", request.v),
        ));
    }
    if request.series.is_empty() {
        return Err(refuse(
            PvTransformError::BadRequest,
            "series is empty".into(),
        ));
    }
    if request.series.len() > PV_TRANSFORM_MAX_HOURS {
        return Err(refuse(
            PvTransformError::TooLarge,
            format!(
                "{} hours, at most {PV_TRANSFORM_MAX_HOURS}",
                request.series.len()
            ),
        ));
    }
    if request
        .series
        .windows(2)
        .any(|w| w[0].valid_at >= w[1].valid_at)
    {
        return Err(refuse(
            PvTransformError::BadRequest,
            "valid_at must rise strictly".into(),
        ));
    }
    if let Some(s) = request
        .series
        .iter()
        .filter_map(|h| h.symbol_id)
        .find(|s| s.fract() != 0.0 || !s.is_finite())
    {
        return Err(refuse(
            PvTransformError::BadRequest,
            format!("symbol_id {s} is not an integer"),
        ));
    }
    Ok(request)
}

/// What the transform answers with: the arrays, where the sun is, and the guard against the fitted-at
/// position.
pub struct PvTransformModel<'a> {
    pub arrays: &'a [PvForecastParams],
    pub model_version: &'a str,
    /// The last live weather message's location; `None` before one arrived.
    pub location: Option<GeoPosition>,
    pub location_guard: LocationGuard,
}

/// Answer one valid request: each hour's site PV, from the live series function with the snow state
/// starting clear.
pub fn pv_transform(model: &PvTransformModel, request: &PvTransformRequest) -> PvTransformReply {
    let Some(location) = model.location else {
        return PvTransformReply::error(
            &request.request_id,
            PvTransformError::NotReady,
            "no live weather message yet: the sun's position is unknown",
        );
    };
    if model.arrays.is_empty() {
        return PvTransformReply::error(
            &request.request_id,
            PvTransformError::Internal,
            "the profile has no weather-sourced PV array",
        );
    }
    let samples: Vec<WeatherForecastSample> = request
        .series
        .iter()
        .filter_map(PvTransformHour::sample)
        .collect();
    let forecast = WeatherForecast {
        source_id: "pv_transform".into(),
        location,
        fetched_at: request.series[0].valid_at,
        samples,
    };
    let per_array: Vec<_> = model
        .arrays
        .iter()
        .map(|params| weather_pv_forecast_series(params, &forecast, PvSnowState::default()))
        .collect();
    let mut computed = 0;
    let series = request
        .series
        .iter()
        .map(|hour| {
            if hour.sample().is_none() {
                return PvTransformSlot {
                    valid_at: hour.valid_at,
                    kw: None,
                    snow_possible: None,
                };
            }
            let slots = per_array.iter().map(|series| &series[computed]);
            let slot = PvTransformSlot {
                valid_at: hour.valid_at,
                kw: Some(slots.clone().map(|s| s.forecast_ac_kw).sum()),
                snow_possible: Some(slots.clone().any(|s| s.snow_possible)),
            };
            computed += 1;
            slot
        })
        .collect();
    PvTransformReply::Answer {
        v: PV_TRANSFORM_VERSION,
        request_id: request.request_id.clone(),
        model_version: model.model_version.to_string(),
        constants_id: constants_id(model.arrays),
        location_guard: model.location_guard,
        series,
    }
}

/// An 8-hex id of the arrays' constants (FNV-1a over their JSON): a new id means a refit, and runs with
/// different ids are not comparable.
pub fn constants_id(arrays: &[PvForecastParams]) -> String {
    let mut hash: u32 = 0x811c_9dc5;
    for params in arrays {
        let json = serde_json::to_string(params).expect("PV params serialise");
        for byte in json.bytes() {
            hash ^= u32::from(byte);
            hash = hash.wrapping_mul(0x0100_0193);
        }
    }
    format!("{hash:08x}")
}

#[cfg(test)]
#[path = "pv_transform_tests.rs"]
mod tests;
