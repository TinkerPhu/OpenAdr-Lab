//! The far PV forecast: the site's PV from the weather message's three-hour samples (`samples_3h`), for the
//! days after the hourly series (`docs/architecture/forecast_publication.md`, "Far PV series").
//!
//! Owns: turning the three-hour samples into the hourly samples the PV hour model takes (the clear-sky
//! index of each period's last hour, interpolated between those hours to each hour's middle), and the mean
//! of each period. Reads: the forecast,
//! its three-hour samples, each array's parameters and snow state, all handed in. Must never: compute PV
//! itself (`solar::weather_pv_forecast_series` does, for the hourly series too) or read a clock.

use chrono::{DateTime, Duration, Utc};

use crate::confidence::mean_slot_confidence;
use crate::pv_model::{MAX_CLEAR_SKY_INDEX, POINTS_PER_HOUR};
use crate::pv_params::PvForecastParams;
use crate::pv_snow::PvSnowState;
use crate::solar::{hour_clear_sky, interpolate_clamped, weather_pv_forecast_series};
use crate::weather::{GeoPosition, WeatherForecast, WeatherForecastSample, WeatherThreeHourSample};

/// The `model_version` of the far series over arrays that run on `fits`: the hourly series' name
/// (`pv_model::model_version`) with every fit as `pv-far-<date>`.
pub fn model_version(fits: &[&str]) -> String {
    crate::pv_model::model_version(fits)
        .split('+')
        .map(|fit| fit.replacen("pv-", "pv-far-", 1))
        .collect::<Vec<_>>()
        .join("+")
}
/// The far series' step: the weather's own three-hour period.
pub const STEP_S: u32 = 10_800;
const PERIOD_H: u32 = 3;
/// An hour whose mean clear-sky irradiance is below this gives no clear-sky index: with the sun this low, SRF's
/// GHI runs well above the clear-sky model's share (14 Dec 2026: 0.58 of clear sky in the hour before sunset,
/// 0.34–0.42 the rest of the day), and in winter that hour is the afternoon period's only one, so its index
/// would be spread over the whole afternoon. The nearest higher-sun index holds instead.
const MIN_CLEAR_SKY_GHI_W_M2: f64 = 150.0;
const MINUTES_PER_HOUR: f64 = 60.0;
const HALF_HOUR: Duration = Duration::minutes(30);

/// The far series of the site: natural PV, average kW per `STEP_S` period, from the first period on.
#[derive(Debug, Clone, PartialEq)]
pub struct FarPvSeries {
    pub start: DateTime<Utc>,
    pub values_kw: Vec<f64>,
    pub confidence: f64,
}

/// A value read at one instant.
struct Reading {
    at: DateTime<Utc>,
    value: f64,
}

/// The site's far PV series: for every three-hour period, the mean of the PV hour model over the period's
/// three hours (summed over `arrays`, each from its own snow state). `None` when there are no
/// three-hour samples; an error when the periods are not 3 h long and back to back.
pub fn far_pv_series(
    arrays: &[(PvForecastParams, PvSnowState)],
    forecast: &WeatherForecast,
    far: &[WeatherThreeHourSample],
) -> Result<Option<FarPvSeries>, String> {
    let Some(first) = far.first() else {
        return Ok(None);
    };
    check_periods(far)?;
    let hours = WeatherForecast {
        source_id: forecast.source_id.clone(),
        location: forecast.location,
        fetched_at: forecast.fetched_at,
        samples: hourly_samples(&forecast.location, forecast.samples.last(), far),
    };
    let mut hour_kw = vec![0.0; hours.samples.len()];
    for (params, snow) in arrays {
        for (sum, slot) in hour_kw
            .iter_mut()
            .zip(weather_pv_forecast_series(params, &hours, *snow))
        {
            *sum += slot.forecast_ac_kw;
        }
    }
    let values_kw = hour_kw
        .chunks(PERIOD_H as usize)
        .map(|period| period.iter().sum::<f64>() / period.len() as f64)
        .collect();
    Ok(Some(FarPvSeries {
        start: first.valid_at,
        values_kw,
        confidence: mean_slot_confidence(&hours.samples),
    }))
}

/// Every period is `PERIOD_H` long and starts where the one before ended: a missing period would shift
/// every later value on the published grid.
fn check_periods(far: &[WeatherThreeHourSample]) -> Result<(), String> {
    let step = Duration::hours(i64::from(PERIOD_H));
    let even = far.iter().all(|p| p.period_h == PERIOD_H)
        && far
            .windows(2)
            .all(|w| w[1].valid_at - w[0].valid_at == step);
    if even {
        Ok(())
    } else {
        Err("the three-hour weather samples are not 3 h periods back to back".to_string())
    }
}

/// The hourly samples (one per hour of each period, stamped at the hour's start like every hourly sample)
/// the PV hour model is run on. Irradiance is the clear-sky index interpolated between the readings to the
/// hour's middle, times the hour's mean clear-sky irradiance; temperature is interpolated the same way. The last hourly sample's reading (at the end of its hour) is
/// the first reading, so the far series joins the hourly one.
fn hourly_samples(
    location: &GeoPosition,
    last_hourly: Option<&WeatherForecastSample>,
    far: &[WeatherThreeHourSample],
) -> Vec<WeatherForecastSample> {
    // (start of the hour the GHI is the mean of, that GHI, instant of the temperature, the temperature)
    let readings = last_hourly
        .map(|h| {
            let end = h.valid_at + Duration::hours(1);
            (h.valid_at, h.ghi_w_m2, end, h.temperature_c)
        })
        .into_iter()
        .chain(far.iter().map(|p| {
            (
                p.irradiance_hour_start(),
                p.irradiance_w_m2,
                p.end(),
                p.temperature_c,
            )
        }));
    let mut temperature = Vec::new();
    let mut clear_sky_index = Vec::new();
    for (hour_start, ghi_w_m2, temperature_at, temperature_c) in readings {
        temperature.push(Reading {
            at: temperature_at,
            value: temperature_c,
        });
        let clear_w_m2 = mean_clear_sky_ghi_w_m2(location, hour_start);
        if clear_w_m2 > MIN_CLEAR_SKY_GHI_W_M2 {
            clear_sky_index.push(Reading {
                at: hour_start + HALF_HOUR,
                value: (ghi_w_m2 / clear_w_m2).clamp(0.0, MAX_CLEAR_SKY_INDEX),
            });
        }
    }
    temperature.sort_by_key(|r| r.at);
    clear_sky_index.sort_by_key(|r| r.at);
    let interpolate = |series: &[Reading], t| {
        if series.is_empty() {
            0.0
        } else {
            interpolate_clamped(series, t, |r| r.at, |r| r.value)
        }
    };
    far.iter()
        .flat_map(|period| (0..PERIOD_H).map(move |i| (period, i)))
        .map(|(period, i)| {
            let hour_start = period.valid_at + Duration::hours(i64::from(i));
            let t = hour_start + HALF_HOUR;
            let index = interpolate(&clear_sky_index, t);
            WeatherForecastSample {
                valid_at: hour_start,
                age_h: period.age_h + i,
                temperature_c: interpolate(&temperature, t),
                ghi_w_m2: index * mean_clear_sky_ghi_w_m2(location, hour_start),
                wind_speed_kmh: None,
                rain_prob_pct: None,
                new_snowfall_cm: period.snow_cmh,
                sky_condition: None,
                irradiance_variability: period.sunshine_minh.map(sunshine_variability),
            }
        })
        .collect()
}

/// The mean clear-sky GHI over the hour from `hour_start` (`solar::hour_clear_sky`): the reference an
/// hour-mean GHI is divided by. Read at one instant instead, the ratio blows up in the hour before sunset,
/// where the instant value is near 0.
fn mean_clear_sky_ghi_w_m2(location: &GeoPosition, hour_start: DateTime<Utc>) -> f64 {
    hour_clear_sky(location, hour_start, POINTS_PER_HOUR).mean_ghi_w_m2
}

/// How broken the sky is over a period from its mean sunshine minutes per hour: 0 = uniform (all sun or
/// none), 1 = half the time. The weather feed's own formula for its hourly `irradiance_variability`.
fn sunshine_variability(sunshine_minh: f64) -> f64 {
    let sun_fraction = (sunshine_minh / MINUTES_PER_HOUR).clamp(0.0, 1.0);
    1.0 - (2.0 * sun_fraction - 1.0).abs()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pv_profile::WeatherPvConfig;
    use chrono::TimeZone;

    const HOMETOWN: GeoPosition = GeoPosition {
        latitude_deg: 46.9480,
        longitude_deg: 7.4474,
    };

    /// A south roof built the way a profile builds it.
    fn params() -> PvForecastParams {
        WeatherPvConfig::from_yaml("tilt_deg: 30.0\nazimuth_deg: 180.0\nrated_kwp: 10.0\n")
            .unwrap()
            .to_params()
    }

    #[test]
    fn model_version_is_the_fit_name_of_the_far_series() {
        assert_eq!(model_version(&["pv-2026-12-27"]), "pv-far-2026-12-27");
        assert_eq!(
            model_version(&["pv-2027-01-05-b", "pv-2026-12-27"]),
            "pv-far-2026-12-27+pv-far-2027-01-05-b"
        );
    }

    fn utc(d: u32, h: u32) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 6, d, h, 0, 0).unwrap()
    }

    /// A period from `start` whose last hour has `clear_sky_index` times the clear-sky irradiance.
    fn period(start: DateTime<Utc>, clear_sky_index: f64) -> WeatherThreeHourSample {
        let last_hour = start + Duration::hours(2);
        WeatherThreeHourSample {
            valid_at: start,
            period_h: 3,
            age_h: 50,
            temperature_c: 20.0,
            irradiance_w_m2: clear_sky_index * mean_clear_sky_ghi_w_m2(&HOMETOWN, last_hour),
            sunshine_minh: Some(60.0),
            snow_cmh: Some(0.0),
        }
    }

    /// Back-to-back periods from `start`, one per clear-sky index.
    fn periods(start: DateTime<Utc>, indices: &[f64]) -> Vec<WeatherThreeHourSample> {
        indices
            .iter()
            .enumerate()
            .map(|(i, k)| period(start + Duration::hours(3 * i as i64), *k))
            .collect()
    }

    /// A forecast whose last hourly sample is the hour before `end`, with `clear_sky_index` in that hour.
    fn forecast(end: DateTime<Utc>, clear_sky_index: f64) -> WeatherForecast {
        WeatherForecast {
            source_id: "test".into(),
            location: HOMETOWN,
            fetched_at: end - Duration::hours(48),
            samples: vec![WeatherForecastSample {
                valid_at: end - Duration::hours(1),
                age_h: 47,
                temperature_c: 20.0,
                ghi_w_m2: clear_sky_index
                    * mean_clear_sky_ghi_w_m2(&HOMETOWN, end - Duration::hours(1)),
                wind_speed_kmh: None,
                rain_prob_pct: None,
                new_snowfall_cm: None,
                sky_condition: None,
                irradiance_variability: Some(0.0),
            }],
        }
    }

    fn series(far: &[WeatherThreeHourSample], hourly: &WeatherForecast) -> FarPvSeries {
        far_pv_series(&[(params(), PvSnowState::default())], hourly, far)
            .unwrap()
            .unwrap()
    }

    // 21 June, UTC: SRF's grid 01/04/07/10/13… local (CEST) is 23/02/05/08/11… UTC.

    #[test]
    fn far_pv_series_has_one_value_per_period_from_the_first() {
        let far = periods(utc(23, 2), &[1.0; 8]);
        let s = series(&far, &forecast(utc(23, 0), 1.0));
        assert_eq!(s.start, utc(23, 2));
        assert_eq!(s.values_kw.len(), 8);
    }

    #[test]
    fn far_pv_series_without_three_hour_samples_is_none() {
        let none = far_pv_series(
            &[(params(), PvSnowState::default())],
            &forecast(utc(23, 0), 1.0),
            &[],
        );
        assert_eq!(none, Ok(None));
    }

    #[test]
    fn far_pv_series_night_periods_are_zero() {
        // 20:00 to 02:00 UTC is night in June at 47° N.
        let far = periods(utc(22, 20), &[1.0, 1.0]);
        let s = series(&far, &forecast(utc(22, 20), 1.0));
        assert_eq!(s.values_kw, vec![0.0, 0.0]);
    }

    #[test]
    fn far_pv_series_dawn_is_lit_from_the_end_of_period_reading() {
        // 02:00–05:00 UTC: sunrise is about 03:30 UTC, the hour before 02:00 is dark. The clear hour 04–05
        // carries the dawn hours; a W/m² interpolation from 0 would lose most of them.
        let far = periods(utc(23, 2), &[1.0, 1.0, 1.0, 1.0]);
        let s = series(&far, &forecast(utc(23, 2), 1.0));
        let (dawn, midday) = (s.values_kw[0], s.values_kw[3]); // 02–05 and 11–14 UTC
        assert!(dawn > 0.0, "dawn {dawn}");
        assert!(dawn < midday, "dawn {dawn}, midday {midday}");
    }

    #[test]
    fn far_pv_series_scales_with_the_clear_sky_index() {
        let clear = series(&periods(utc(23, 8), &[1.0]), &forecast(utc(23, 8), 1.0));
        let half = series(&periods(utc(23, 8), &[0.5]), &forecast(utc(23, 8), 0.5));
        let ratio = half.values_kw[0] / clear.values_kw[0];
        assert!((0.4..0.6).contains(&ratio), "ratio {ratio}");
    }

    #[test]
    fn far_pv_series_joins_the_last_hourly_reading() {
        // The first period starts 2 h after the last hourly hour; its first hours lie between that hour's
        // reading and the period's own last hour.
        let far = periods(utc(23, 8), &[0.2]);
        let after_clear = series(&far, &forecast(utc(23, 6), 1.0));
        let after_dull = series(&far, &forecast(utc(23, 6), 0.2));
        assert!(
            after_clear.values_kw[0] > after_dull.values_kw[0],
            "{} vs {}",
            after_clear.values_kw[0],
            after_dull.values_kw[0]
        );
    }

    #[test]
    fn far_pv_series_starts_with_a_period_that_overlaps_the_hourly_end() {
        // SRF's three-hour grid rarely meets the end of the hourly samples; the weather feed then also sends
        // the period that covers that end, so the two series overlap instead of leaving a gap.
        let far = periods(utc(23, 6), &[1.0, 1.0]); // 06–09 and 09–12 UTC
        let s = series(&far, &forecast(utc(23, 8), 1.0)); // hourly up to 08:00 UTC
        assert_eq!(s.start, utc(23, 6));
        assert_eq!(s.values_kw.len(), 2);
        assert!(s.values_kw[0] > 0.0, "{:?}", s.values_kw);
    }

    #[test]
    fn far_pv_series_sums_the_arrays() {
        let far = periods(utc(23, 8), &[1.0]);
        let hourly = forecast(utc(23, 8), 1.0);
        let one = series(&far, &hourly).values_kw[0];
        let two = far_pv_series(
            &[
                (params(), PvSnowState::default()),
                (params(), PvSnowState::default()),
            ],
            &hourly,
            &far,
        )
        .unwrap()
        .unwrap()
        .values_kw[0];
        assert!((two - 2.0 * one).abs() < 1e-9);
    }

    #[test]
    fn far_pv_series_a_covered_array_stays_covered_in_the_cold() {
        let mut far = periods(utc(23, 8), &[1.0]);
        far[0].temperature_c = -5.0;
        let mut hourly = forecast(utc(23, 8), 1.0);
        hourly.samples[0].temperature_c = -5.0;
        let covered = far_pv_series(&[(params(), PvSnowState { covered: true })], &hourly, &far)
            .unwrap()
            .unwrap();
        assert_eq!(covered.values_kw, vec![0.0]);
    }

    #[test]
    fn far_pv_series_refuses_periods_with_a_gap() {
        let mut far = periods(utc(23, 2), &[1.0, 1.0]);
        far[1].valid_at += Duration::hours(3);
        let err = far_pv_series(
            &[(params(), PvSnowState::default())],
            &forecast(utc(23, 2), 1.0),
            &far,
        )
        .unwrap_err();
        assert!(err.contains("3 h"), "{err}");
    }

    #[test]
    fn far_pv_series_confidence_is_lower_for_a_broken_sky() {
        let mut broken = periods(utc(23, 8), &[1.0]);
        broken[0].sunshine_minh = Some(30.0);
        let hourly = forecast(utc(23, 8), 1.0);
        let steady = series(&periods(utc(23, 8), &[1.0]), &hourly).confidence;
        let broken = series(&broken, &hourly).confidence;
        assert!(broken < steady, "broken {broken}, steady {steady}");
    }

    /// SRF's answer for 26 Nov 2026 at the example location (InfluxTransformers/examples/srfMeteoV2.json in the
    /// weather producer): hourly GHI for the hours starting 00..20 UTC, and the three-hour irradiance of the
    /// periods starting 00, 03 … 18 UTC. A three-hour value equals the hourly value of the period's last hour.
    const NOV26_HOURLY_GHI: [f64; 21] = [
        0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 8.0, 25.0, 53.0, 83.0, 108.0, 103.0, 83.0, 50.0, 0.0,
        0.0, 0.0, 0.0, 0.0, 0.0,
    ];
    const NOV26_THREE_HOUR_GHI: [f64; 7] = [0.0, 0.0, 25.0, 108.0, 50.0, 0.0, 0.0];

    fn nov26(h: u32) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 11, 26, h, 0, 0).unwrap()
    }

    fn hourly_sample(valid_at: DateTime<Utc>, ghi_w_m2: f64) -> WeatherForecastSample {
        WeatherForecastSample {
            valid_at,
            age_h: 0,
            temperature_c: 2.0,
            ghi_w_m2,
            wind_speed_kmh: None,
            rain_prob_pct: None,
            new_snowfall_cm: None,
            sky_condition: None,
            irradiance_variability: Some(0.0),
        }
    }

    #[test]
    fn far_pv_series_matches_the_hourly_model_on_a_real_day() {
        let far: Vec<_> = NOV26_THREE_HOUR_GHI
            .iter()
            .enumerate()
            .map(|(i, ghi)| WeatherThreeHourSample {
                irradiance_w_m2: *ghi,
                temperature_c: 2.0,
                sunshine_minh: Some(0.0),
                ..period(nov26(3 * i as u32), 0.0)
            })
            .collect();
        let before = WeatherForecast {
            samples: vec![hourly_sample(nov26(0) - Duration::hours(1), 0.0)],
            ..forecast(nov26(0), 0.0)
        };
        let far_kwh: f64 = series(&far, &before).values_kw.iter().sum::<f64>() * 3.0;
        let hourly = WeatherForecast {
            samples: (0..21)
                .map(|h| hourly_sample(nov26(h), NOV26_HOURLY_GHI[h as usize]))
                .collect(),
            ..forecast(nov26(0), 0.0)
        };
        let hourly_kwh: f64 =
            weather_pv_forecast_series(&params(), &hourly, PvSnowState::default())
                .iter()
                .map(|slot| slot.forecast_ac_kw)
                .sum();
        let ratio = far_kwh / hourly_kwh;
        assert!(
            (0.8..1.25).contains(&ratio),
            "far {far_kwh:.2} kWh, hourly {hourly_kwh:.2} kWh"
        );
    }

    /// SRF's hourly forecast of 14 Dec 2026 (published 13 Dec) for the hours starting 05..17 UTC: GHI and
    /// temperature. A December day whose last lit hour (14–15 UTC) is brighter against the clear sky than midday.
    const DEC14_HOURLY_GHI: [f64; 13] = [
        0.0, 0.0, 0.0, 44.0, 83.0, 114.0, 136.0, 119.0, 92.0, 53.0, 0.0, 0.0, 0.0,
    ];
    const DEC14_HOURLY_TEMPERATURE_C: [f64; 13] = [
        4.0, 4.0, 4.0, 4.0, 5.0, 6.0, 7.0, 7.0, 7.0, 7.0, 7.0, 6.0, 6.0,
    ];

    /// A west-facing array like the lab's.
    fn west_array() -> PvForecastParams {
        WeatherPvConfig::from_yaml(
            "tilt_deg: 22.0\nazimuth_deg: 267.0\nrated_kwp: 14.4\nperformance_ratio: 0.84\n",
        )
        .unwrap()
        .to_params()
    }

    #[test]
    fn far_pv_series_a_bright_hour_before_sunset_does_not_lift_the_afternoon() {
        let dec14 =
            |h: i64| Utc.with_ymd_and_hms(2026, 12, 14, 5, 0, 0).unwrap() + Duration::hours(h - 5);
        let hour = |h: i64| {
            let i = (h - 5) as usize;
            WeatherForecastSample {
                temperature_c: DEC14_HOURLY_TEMPERATURE_C[i],
                ..hourly_sample(dec14(h), DEC14_HOURLY_GHI[i])
            }
        };
        // The reference: every hour known (each hour's GHI is its mean, the model integrates the hour).
        let full = WeatherForecast {
            samples: (5..18).map(hour).collect(),
            ..forecast(dec14(6), 0.0)
        };
        let reference_kw = weather_pv_forecast_series(&west_array(), &full, PvSnowState::default());
        // The far model: only each period's last hour, as SRF sends it.
        let far: Vec<_> = [6, 9, 12, 15]
            .iter()
            .map(|start| WeatherThreeHourSample {
                irradiance_w_m2: hour(start + 2).ghi_w_m2,
                temperature_c: hour(start + 2).temperature_c,
                sunshine_minh: Some(0.0),
                ..period(dec14(*start), 0.0)
            })
            .collect();
        let before = WeatherForecast {
            samples: vec![hour(5)],
            ..forecast(dec14(6), 0.0)
        };
        let far_kw = far_pv_series(&[(west_array(), PvSnowState::default())], &before, &far)
            .unwrap()
            .unwrap()
            .values_kw;
        let reference_period_kw: Vec<f64> = (0..4)
            .map(|k| {
                reference_kw[1 + 3 * k..4 + 3 * k]
                    .iter()
                    .map(|s| s.forecast_ac_kw)
                    .sum::<f64>()
                    / 3.0
            })
            .collect();
        for (far, reference) in far_kw.iter().zip(&reference_period_kw) {
            if *reference > 0.5 {
                // pv-2026-12-27's direct share switches steeply around a clear-sky index of 0.5, so an
                // index interpolated across the period misses a single period by up to ~17 % (12–15 UTC
                // here); the day's energy below stays within 5 %.
                let ratio = far / reference;
                assert!(
                    (0.80..1.10).contains(&ratio),
                    "far {far_kw:?}, reference {reference_period_kw:?}"
                );
            }
        }
        let energy_ratio = far_kw.iter().sum::<f64>() / reference_period_kw.iter().sum::<f64>();
        assert!(
            (0.95..1.05).contains(&energy_ratio),
            "far {far_kw:?}, reference {reference_period_kw:?}"
        );
    }

    #[test]
    fn far_pv_series_a_period_of_constant_index_is_the_mean_of_its_three_hours() {
        // The hourly reading before the period has the same clear-sky index, so every hour of the period
        // gets index 0.6: the period's value is the mean of the hour model over its three hours.
        let start = utc(23, 8);
        let far = periods(start, &[0.6]);
        let s = series(&far, &forecast(start, 0.6));
        let hours = WeatherForecast {
            samples: (0..3)
                .map(|h| {
                    let t = start + Duration::hours(h);
                    WeatherForecastSample {
                        temperature_c: 20.0,
                        irradiance_variability: Some(0.0),
                        new_snowfall_cm: Some(0.0),
                        ..hourly_sample(t, 0.6 * mean_clear_sky_ghi_w_m2(&HOMETOWN, t))
                    }
                })
                .collect(),
            ..forecast(start, 0.6)
        };
        let mean: f64 = weather_pv_forecast_series(&params(), &hours, PvSnowState::default())
            .iter()
            .map(|slot| slot.forecast_ac_kw)
            .sum::<f64>()
            / 3.0;
        assert!(
            (s.values_kw[0] - mean).abs() < 1e-9,
            "{} vs {mean}",
            s.values_kw[0]
        );
    }

    #[test]
    fn sunshine_variability_is_zero_for_a_uniform_sky_and_one_at_half() {
        assert_eq!(sunshine_variability(0.0), 0.0);
        assert_eq!(sunshine_variability(60.0), 0.0);
        assert_eq!(sunshine_variability(30.0), 1.0);
    }
}
