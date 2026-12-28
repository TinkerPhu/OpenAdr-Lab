//! `GET /weather` — read-only visibility into the weather-forecast plugin:
//! the most recently received forecast plus, when a `weather_pv` profile
//! section is configured, its derived PV forecast. See
//! docs/architecture/weather_forecast.md and the weather-forecast-visibility
//! OpenSpec change. Computes its own view independently of the planner's PV
//! input (`tasks::planning::spawn_planning`) — both resolve through
//! `entities::solar::resolve_weather_pv_kw`/`weather_pv_forecast_series`
//! (R-50), so the two can't silently diverge, but this route never blocks
//! on or feeds the solve path itself.

use axum::{extract::State, Json};
use chrono::Duration;
use serde::Serialize;
use ts_rs::TS;

use crate::app_ctx::{PvModelInfo, Weather, WeatherPvParams};
use crate::entities::pv_snow::PvSnowState;
use crate::entities::solar::{weather_pv_forecast_series, WeatherPvForecastSlot};
use crate::entities::weather::WeatherForecast;
use crate::state::AppState;
use lab_core::fleet_channel::ForecastPinState;
use lab_forecast::pv_model::{location_guard, LocationGuard};
use lab_forecast::pv_profile::PvModelCard;
use lab_forecast::received_forecasts::{source_views, ForecastSourceView, ReceivedForecasts};

/// Cached forecasts older than this are still shown (never hidden) but
/// flagged `status: "stale"` — mirrors `WeatherForecast::is_fresh`'s own
/// starting default (see docs/architecture/weather_forecast.md's staleness
/// policy discussion).
const STALENESS_THRESHOLD: Duration = Duration::hours(2);

#[derive(Debug, Serialize, PartialEq, TS)]
#[serde(rename_all = "snake_case")]
pub enum WeatherStatus {
    Ok,
    Stale,
    NoForecast,
}

#[derive(Serialize, TS)]
pub struct WeatherResponse {
    status: WeatherStatus,
    is_fresh: bool,
    /// Transport heartbeat (R-52): whether the configured source has been
    /// heard from recently. Independent of `is_fresh`, which judges the
    /// *content* age of the last received forecast — a source can go
    /// offline while its last forecast is still within the staleness
    /// window, or vice versa.
    source_alive: bool,
    raw: Option<WeatherForecast>,
    /// Each PV array's derived forecast, by asset id (W5b): one series per array with a
    /// `weather:` block, from its own geometry and rating. Empty without a forecast or config.
    derived: std::collections::BTreeMap<String, Vec<WeatherPvForecastSlot>>,
    /// Whether the PV asset concludes its panels are snow-covered right now (R-55): the state
    /// `derived` starts from, so a covered panel is shown covered until the melt condition.
    pv_snow_covered_now: bool,
    /// Which source each series is planned on (`docs/architecture/forecast_publication.md`): the
    /// lab-forecaster's retained message or this VEN's own computation, how old the newest forecaster
    /// message is and why it was refused, by series key (`pv/<array_id>`, `base_load`).
    forecast_sources: std::collections::BTreeMap<String, ForecastSourceView>,
    /// Each PV array's model card, by asset id: the model version, every constant in force (with the
    /// terrain horizon) and which ones are defaults.
    pv_model: std::collections::BTreeMap<String, PvModelCard>,
    /// How the forecast's location relates to the position the PV constants were fitted at;
    /// `None` without a forecast.
    location_guard: Option<LocationGuard>,
    /// Whether the fleet has pinned this VEN's forecast inputs (`entities::forecast_pin`): while it
    /// has, `raw` and the forecaster's series are the ones held at `since`.
    #[ts(
        type = "{ pinned: boolean, since: string | null, until: string | null, weather_issued_at: string | null }"
    )]
    forecast_pin: ForecastPinState,
}

/// Pure response builder — testable without `AppCtx`, same shape as
/// `system::build_health_response`/`build_vtn_status_response`.
fn build_weather_response(
    forecast: Option<WeatherForecast>,
    pv_params: &WeatherPvParams,
    source_alive: bool,
    now: chrono::DateTime<chrono::Utc>,
    initial_snow: PvSnowState,
    received: &ReceivedForecasts,
    pv_model: &PvModelInfo,
) -> WeatherResponse {
    let is_fresh = forecast
        .as_ref()
        .is_some_and(|f| f.is_fresh(now, STALENESS_THRESHOLD));
    let status = match &forecast {
        None => WeatherStatus::NoForecast,
        Some(_) if is_fresh => WeatherStatus::Ok,
        Some(_) => WeatherStatus::Stale,
    };
    let derived = match &forecast {
        Some(f) => pv_params
            .iter()
            .map(|(id, params)| {
                (
                    id.clone(),
                    weather_pv_forecast_series(params, f, initial_snow),
                )
            })
            .collect(),
        None => Default::default(),
    };
    let location_guard = forecast
        .as_ref()
        .map(|f| location_guard(pv_model.fit_reference.as_ref(), &f.location));
    WeatherResponse {
        status,
        is_fresh,
        source_alive,
        raw: forecast,
        derived,
        pv_snow_covered_now: initial_snow.covered,
        forecast_sources: source_views(
            received,
            &pv_params.keys().cloned().collect::<Vec<_>>(),
            now,
        ),
        pv_model: pv_model.cards.clone(),
        location_guard,
        forecast_pin: ForecastPinState::default(),
    }
}

pub async fn get_weather(
    State(weather): State<Weather>,
    State(weather_pv_params): State<WeatherPvParams>,
    State(state): State<AppState>,
    State(pv_model): State<PvModelInfo>,
) -> Json<WeatherResponse> {
    let forecast = weather.latest().await;
    let source_alive = weather.is_alive();
    let mut response = build_weather_response(
        forecast,
        &weather_pv_params,
        source_alive,
        chrono::Utc::now(),
        state.pv_snow_state().await,
        &state.received_forecasts().await,
        &pv_model,
    );
    response.forecast_pin = state.forecast_pin_state().await;
    Json(response)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entities::weather::{GeoPosition, WeatherForecastSample};
    use crate::services::test_support::pv_arrays::{
        pv_params_from_weather_yaml, south_roof_10_kwp,
    };
    use chrono::{TimeZone, Utc};
    use lab_forecast::pv_params::PvForecastParams;

    fn sample_forecast(fetched_at: chrono::DateTime<chrono::Utc>) -> WeatherForecast {
        WeatherForecast {
            source_id: "srf_meteo".into(),
            location: GeoPosition {
                latitude_deg: 46.9480,
                longitude_deg: 7.4474,
            },
            fetched_at,
            samples: vec![WeatherForecastSample {
                valid_at: fetched_at + Duration::hours(1),
                age_h: 1,
                temperature_c: 16.0,
                ghi_w_m2: 300.0,
                wind_speed_kmh: None,
                rain_prob_pct: None,
                new_snowfall_cm: None,
                sky_condition: None,
                irradiance_variability: None,
            }],
        }
    }

    fn arrays(entries: &[(&str, PvForecastParams)]) -> WeatherPvParams {
        entries.iter().map(|(id, p)| (id.to_string(), *p)).collect()
    }

    /// W5b: two arrays facing east and west under one forecast derive different power: the
    /// east array produces more in the morning, the west array more in the afternoon.
    #[test]
    fn east_and_west_arrays_derive_their_own_forecasts() {
        let fetched_at = Utc.with_ymd_and_hms(2026, 6, 21, 4, 0, 0).unwrap();
        let mut forecast = sample_forecast(fetched_at);
        forecast.samples = [7, 15]
            .iter()
            .map(|&h| WeatherForecastSample {
                valid_at: Utc.with_ymd_and_hms(2026, 6, 21, h, 0, 0).unwrap(),
                ghi_w_m2: 600.0,
                ..forecast.samples[0].clone()
            })
            .collect();
        let facing = |azimuth_deg: f64| {
            pv_params_from_weather_yaml(&format!(
                "tilt_deg: 40.0\nazimuth_deg: {azimuth_deg}\nrated_kwp: 10.0\n"
            ))
        };
        let resp = build_weather_response(
            Some(forecast),
            &arrays(&[("pv-east", facing(90.0)), ("pv-west", facing(270.0))]),
            true,
            fetched_at,
            PvSnowState::default(),
            &ReceivedForecasts::default(),
            &PvModelInfo::default(),
        );
        let kw = |id: &str, i: usize| resp.derived[id][i].forecast_ac_kw;
        assert!(
            kw("pv-east", 0) > kw("pv-west", 0),
            "morning (05:00 UTC): east > west"
        );
        assert!(
            kw("pv-west", 1) > kw("pv-east", 1),
            "afternoon (13:00 UTC): west > east"
        );
    }

    fn sample_params() -> PvForecastParams {
        south_roof_10_kwp()
    }

    #[test]
    fn the_response_shows_each_arrays_pv_model_and_the_location_guard() {
        // One array's `weather:` block, read the way the profile reads it.
        let block = lab_forecast::pv_profile::WeatherPvConfig::from_yaml(&format!(
            "tilt_deg: 30.0\nazimuth_deg: 180.0\nrated_kwp: 10.0\nkt_mid: 0.45\nhorizon:\n  low_deg: [{low}]\n  high_deg: [{high}]\n",
            low = vec!["4"; 72].join(", "),
            high = vec!["6"; 72].join(", ")
        ))
        .unwrap();
        let params: WeatherPvParams = [("pv".to_string(), block.to_params())].into();
        let fetched_at = Utc.with_ymd_and_hms(2026, 7, 19, 5, 54, 48).unwrap();
        let forecast = sample_forecast(fetched_at);
        let respond = |fit_reference| {
            let info = PvModelInfo {
                cards: [("pv".to_string(), block.model_card())].into(),
                fit_reference,
            };
            build_weather_response(
                Some(forecast.clone()),
                &params,
                true,
                fetched_at,
                PvSnowState::default(),
                &ReceivedForecasts::default(),
                &info,
            )
        };
        let resp = respond(None);
        let card = &resp.pv_model["pv"];
        assert_eq!(card.model_version, lab_forecast::pv_profile::DEFAULT_FIT);
        assert_eq!(card.params.model.kt_mid, 0.45);
        assert_eq!(card.params.horizon.unwrap().bands[0].high_deg, 6.0);
        assert!(card.defaulted.contains(&"kt_width".to_string()));
        assert!(!card.defaulted.contains(&"kt_mid".to_string()));
        assert!(!card.defaulted.contains(&"horizon".to_string()));
        assert_eq!(resp.location_guard, Some(LocationGuard::NoReference));
        let json = serde_json::to_value(&resp).unwrap();
        assert_eq!(json["location_guard"]["state"], "no_reference");
        assert_eq!(
            json["pv_model"]["pv"]["params"]["horizon"]["bands"]
                .as_array()
                .unwrap()
                .len(),
            72
        );
        let moved = respond(Some(GeoPosition {
            latitude_deg: forecast.location.latitude_deg + 0.05,
            ..forecast.location
        }));
        assert!(matches!(
            moved.location_guard,
            Some(LocationGuard::Moved { .. })
        ));
    }

    #[test]
    fn forecast_sources_name_the_source_of_every_array_and_the_base_load() {
        let now = Utc.with_ymd_and_hms(2026, 7, 19, 6, 5, 0).unwrap();
        let resp = build_weather_response(
            None,
            &arrays(&[("pv", sample_params())]),
            false,
            now,
            PvSnowState::default(),
            &ReceivedForecasts::default(),
            &PvModelInfo::default(),
        );
        let keys: Vec<&str> = resp.forecast_sources.keys().map(String::as_str).collect();
        assert_eq!(keys, ["base_load", "pv/pv"]);
        assert!(resp
            .forecast_sources
            .values()
            .all(|v| v.source == lab_forecast::received_forecasts::ForecastSourceKind::InProcess));
    }

    #[test]
    fn fresh_forecast_with_config_returns_ok_with_both_raw_and_derived() {
        let now = Utc.with_ymd_and_hms(2026, 7, 19, 6, 5, 0).unwrap();
        let fetched_at = Utc.with_ymd_and_hms(2026, 7, 19, 5, 54, 48).unwrap();
        let resp = build_weather_response(
            Some(sample_forecast(fetched_at)),
            &arrays(&[("pv", sample_params())]),
            true,
            now,
            PvSnowState::default(),
            &ReceivedForecasts::default(),
            &PvModelInfo::default(),
        );
        assert_eq!(resp.status, WeatherStatus::Ok);
        assert!(resp.is_fresh);
        assert!(resp.raw.is_some());
        assert_eq!(resp.derived["pv"].len(), 1);
    }

    #[test]
    fn an_observed_covered_panel_starts_the_derived_series_covered() {
        let now = Utc.with_ymd_and_hms(2026, 7, 19, 6, 5, 0).unwrap();
        let fetched_at = Utc.with_ymd_and_hms(2026, 7, 19, 5, 54, 48).unwrap();
        let mut cold = sample_forecast(fetched_at);
        cold.samples[0].temperature_c = -3.0; // below the melt threshold: a covered panel stays so
        let resp = build_weather_response(
            Some(cold),
            &arrays(&[("pv", sample_params())]),
            true,
            now,
            PvSnowState { covered: true },
            &ReceivedForecasts::default(),
            &PvModelInfo::default(),
        );
        assert!(resp.pv_snow_covered_now);
        assert!(resp.derived["pv"][0].snow_covered);
    }

    #[test]
    fn stale_forecast_still_returns_raw_but_flags_stale() {
        let now = Utc.with_ymd_and_hms(2026, 7, 19, 6, 0, 0).unwrap();
        let fetched_at = Utc.with_ymd_and_hms(2026, 7, 19, 3, 0, 0).unwrap(); // 3h old
        let resp = build_weather_response(
            Some(sample_forecast(fetched_at)),
            &arrays(&[("pv", sample_params())]),
            true,
            now,
            PvSnowState::default(),
            &ReceivedForecasts::default(),
            &PvModelInfo::default(),
        );
        assert_eq!(resp.status, WeatherStatus::Stale);
        assert!(!resp.is_fresh);
        assert!(
            resp.raw.is_some(),
            "stale forecast must still be shown, not hidden"
        );
    }

    #[test]
    fn no_forecast_returns_null_raw_and_no_forecast_status() {
        let now = Utc.with_ymd_and_hms(2026, 7, 19, 6, 0, 0).unwrap();
        let resp = build_weather_response(
            None,
            &arrays(&[("pv", sample_params())]),
            false,
            now,
            PvSnowState::default(),
            &ReceivedForecasts::default(),
            &PvModelInfo::default(),
        );
        assert_eq!(resp.status, WeatherStatus::NoForecast);
        assert!(resp.raw.is_none());
        assert!(resp.derived.is_empty());
    }

    #[test]
    fn forecast_present_without_config_returns_null_derived() {
        let now = Utc.with_ymd_and_hms(2026, 7, 19, 6, 5, 0).unwrap();
        let fetched_at = Utc.with_ymd_and_hms(2026, 7, 19, 5, 54, 48).unwrap();
        let resp = build_weather_response(
            Some(sample_forecast(fetched_at)),
            &WeatherPvParams::new(),
            true,
            now,
            PvSnowState::default(),
            &ReceivedForecasts::default(),
            &PvModelInfo::default(),
        );
        assert_eq!(resp.status, WeatherStatus::Ok);
        assert!(resp.raw.is_some());
        assert!(resp.derived.is_empty());
    }

    #[test]
    fn source_alive_reflects_the_passed_in_flag_independent_of_forecast_freshness() {
        let now = Utc.with_ymd_and_hms(2026, 7, 19, 6, 5, 0).unwrap();
        let fetched_at = Utc.with_ymd_and_hms(2026, 7, 19, 6, 4, 0).unwrap();
        let resp = build_weather_response(
            Some(sample_forecast(fetched_at)),
            &arrays(&[("pv", sample_params())]),
            false,
            now,
            PvSnowState::default(),
            &ReceivedForecasts::default(),
            &PvModelInfo::default(),
        );
        assert_eq!(resp.status, WeatherStatus::Ok);
        assert!(resp.is_fresh);
        assert!(
            !resp.source_alive,
            "source_alive must reflect the transport heartbeat, not forecast freshness"
        );
    }
}
