use super::*;
use crate::pv_params::{HorizonBand, NearObstacles};
use crate::pv_profile::{WeatherPvConfig, DEFAULT_FIT};
use crate::solar::solar_position;
use crate::weather::SkyCondition;
use chrono::{Duration, TimeZone};

// The public placeholder position of the repo's profiles.
const HOMETOWN: GeoPosition = GeoPosition {
    latitude_deg: 46.9480,
    longitude_deg: 7.4474,
};

/// A west roof built the way a profile builds it, with every model constant at its default.
fn west_roof() -> PvForecastParams {
    WeatherPvConfig::from_yaml("tilt_deg: 22.0\nazimuth_deg: 267.0\nrated_kwp: 10.0\n")
        .unwrap()
        .to_params()
}

fn sample(
    valid_at: DateTime<Utc>,
    ghi_w_m2: f64,
    sky: Option<SkyCondition>,
) -> WeatherForecastSample {
    WeatherForecastSample {
        valid_at,
        age_h: 1,
        temperature_c: 20.0,
        ghi_w_m2,
        wind_speed_kmh: Some(5.0),
        rain_prob_pct: None,
        new_snowfall_cm: None,
        sky_condition: sky,
        irradiance_variability: None,
    }
}

fn kw(params: &PvForecastParams, s: &WeatherForecastSample) -> f64 {
    hour_ac_kw(params, &HOMETOWN, s, PvSnowState::default())
}

/// GHI at clear-sky index `kt` for the hour starting at `t`.
fn ghi_at_index(t: DateTime<Utc>, kt: f64) -> f64 {
    kt * hour_clear_sky(&HOMETOWN, t, POINTS_PER_HOUR).mean_ghi_w_m2
}

fn flat_horizon(low_deg: f64, high_deg: f64) -> PvHorizon {
    PvHorizon {
        bands: [HorizonBand { low_deg, high_deg }; HORIZON_BANDS],
        near_obstacles: None,
    }
}

fn utc(y: i32, mo: u32, d: u32, h: u32, mi: u32) -> DateTime<Utc> {
    Utc.with_ymd_and_hms(y, mo, d, h, mi, 0).unwrap()
}

#[test]
fn hour_ac_kw_counts_the_lit_part_of_the_hour_the_sun_rises_in() {
    let start = utc(2026, 6, 21, 3, 0);
    assert!(
        solar_position(&HOMETOWN, start).elevation_deg < 0.0,
        "the hour starts before sunrise"
    );
    assert!(solar_position(&HOMETOWN, start + Duration::hours(1)).elevation_deg > 0.0);
    let s = sample(start, 20.0, Some(SkyCondition::Clear));
    assert!(
        kw(&west_roof(), &s) > 0.0,
        "the sun at the hour's start alone would give 0"
    );
}

#[test]
fn hour_ac_kw_counts_the_lit_part_of_the_hour_the_sun_sets_in() {
    let start = utc(2026, 6, 21, 19, 0);
    assert!(solar_position(&HOMETOWN, start).elevation_deg > 0.0);
    assert!(
        solar_position(&HOMETOWN, start + Duration::hours(1)).elevation_deg < 0.0,
        "the hour ends after sunset"
    );
    let s = sample(start, 15.0, Some(SkyCondition::Clear));
    assert!(kw(&west_roof(), &s) > 0.0);
}

#[test]
fn hour_ac_kw_is_zero_at_night() {
    let s = sample(utc(2026, 6, 21, 23, 0), 0.0, None);
    assert_eq!(kw(&west_roof(), &s), 0.0);
}

#[test]
fn an_overcast_hour_has_less_direct_light_than_a_clear_one_at_the_same_index() {
    let start = utc(2026, 6, 21, 14, 0);
    let ghi = ghi_at_index(start, 0.8);
    let clear = kw(&west_roof(), &sample(start, ghi, Some(SkyCondition::Clear)));
    let overcast = kw(
        &west_roof(),
        &sample(start, ghi, Some(SkyCondition::Overcast)),
    );
    // On a roof turned to the afternoon sun direct light counts for more than diffuse light.
    assert!(clear > overcast, "clear={clear} overcast={overcast}");
}

#[test]
fn a_sample_without_sky_condition_uses_the_share_for_other_conditions() {
    let start = utc(2026, 6, 21, 14, 0);
    let ghi = ghi_at_index(start, 0.6);
    let none = kw(&west_roof(), &sample(start, ghi, None));
    let fog = kw(&west_roof(), &sample(start, ghi, Some(SkyCondition::Fog)));
    assert!(none > 0.0);
    assert!((none - fog).abs() < 1e-12);
}

#[test]
fn the_direct_share_rises_with_the_clear_sky_index() {
    let start = utc(2026, 6, 21, 14, 0);
    let roof = west_roof();
    let per_ghi = |kt: f64| {
        let ghi = ghi_at_index(start, kt);
        kw(&roof, &sample(start, ghi, Some(SkyCondition::PartlyCloudy))) / ghi
    };
    assert!(
        per_ghi(0.9) > per_ghi(0.2),
        "brighter hours carry more direct light per W/m2"
    );
}

#[test]
fn a_sun_behind_the_hill_leaves_only_diffuse_and_reflected_light() {
    // 21 Dec, 13:00 UTC: the sun stays below 20 deg; a 30 deg horizon hides it all hour.
    let start = utc(2026, 12, 21, 13, 0);
    let ghi = ghi_at_index(start, 0.8);
    let s = sample(start, ghi, Some(SkyCondition::Clear));
    let mut hidden = west_roof();
    hidden.horizon = Some(flat_horizon(30.0, 30.0));
    let mut no_direct = west_roof();
    no_direct.model.direct_share.clear = 0.0;
    let behind = kw(&hidden, &s);
    // Without direct light the whole GHI is diffuse; behind the hill the direct part is lost, so
    // the hidden roof gets less than the all-diffuse one but more than nothing.
    assert!(behind > 0.0);
    assert!(behind < kw(&west_roof(), &s));
    assert!(behind < kw(&no_direct, &s));
}

#[test]
fn sunlit_share_is_zero_below_the_band_one_above_it_and_half_in_its_middle() {
    let h = flat_horizon(12.0, 14.0);
    let sun = |el: f64| SolarPosition {
        elevation_deg: el,
        azimuth_deg: 240.0,
    };
    assert_eq!(sunlit_share(Some(&h), &sun(10.0), 0.5), 0.0);
    assert!((sunlit_share(Some(&h), &sun(13.0), 0.5) - 0.5).abs() < 1e-12);
    assert_eq!(sunlit_share(Some(&h), &sun(15.0), 0.5), 1.0);
    assert_eq!(sunlit_share(None, &sun(1.0), 0.5), 1.0, "no horizon: flat");
}

#[test]
fn near_obstacles_pass_their_winter_share_in_january_and_summer_share_in_july() {
    let mut h = flat_horizon(30.0, 30.0);
    h.near_obstacles = Some(NearObstacles {
        from_azimuth_deg: 60.0,
        to_azimuth_deg: 200.0,
        transmittance_summer: 0.36,
        transmittance_winter: 0.19,
    });
    let behind_trees = SolarPosition {
        elevation_deg: 10.0,
        azimuth_deg: 120.0,
    };
    let behind_hill = SolarPosition {
        elevation_deg: 10.0,
        azimuth_deg: 250.0,
    };
    let january = leaf_season(utc(2027, 1, 15, 12, 0));
    let july = leaf_season(utc(2026, 7, 16, 12, 0));
    assert!(january.abs() < 1e-3 && (july - 1.0).abs() < 1e-3);
    assert!((sunlit_share(Some(&h), &behind_trees, january) - 0.19).abs() < 1e-3);
    assert!((sunlit_share(Some(&h), &behind_trees, july) - 0.36).abs() < 1e-3);
    assert_eq!(
        sunlit_share(Some(&h), &behind_hill, july),
        0.0,
        "outside the sector: solid"
    );
}

#[test]
fn in_sector_handles_a_sector_through_north() {
    assert!(in_sector(10.0, 300.0, 30.0));
    assert!(in_sector(310.0, 300.0, 30.0));
    assert!(!in_sector(100.0, 300.0, 30.0));
    assert!(in_sector(100.0, 60.0, 200.0));
}

#[test]
fn a_calm_hour_gives_less_power_than_a_windy_one() {
    let start = utc(2026, 6, 21, 14, 0);
    let mut calm = sample(start, ghi_at_index(start, 0.9), Some(SkyCondition::Clear));
    calm.wind_speed_kmh = Some(0.0);
    let mut windy = calm.clone();
    windy.wind_speed_kmh = Some(20.0);
    assert!(kw(&west_roof(), &calm) < kw(&west_roof(), &windy));
}

#[test]
fn the_ac_limit_caps_the_hour_and_the_performance_ratio_scales_it() {
    let start = utc(2026, 6, 21, 14, 0);
    let s = sample(start, ghi_at_index(start, 1.0), Some(SkyCondition::Clear));
    let mut capped = west_roof();
    capped.ac_limit_kw = Some(1.0);
    assert!(kw(&capped, &s) <= 1.0 + 1e-9);
    let mut full = west_roof();
    full.performance_ratio = 0.8;
    let mut half = west_roof();
    half.performance_ratio = 0.4;
    assert!((kw(&full, &s) - 2.0 * kw(&half, &s)).abs() < 1e-9);
}

#[test]
fn snow_cover_leaves_the_covered_output_fraction() {
    let start = utc(2026, 1, 15, 11, 0);
    let s = sample(start, ghi_at_index(start, 0.9), Some(SkyCondition::Clear));
    let mut params = west_roof();
    params.snow.covered_output_fraction = 0.1;
    let free = hour_ac_kw(&params, &HOMETOWN, &s, PvSnowState::default());
    let covered = hour_ac_kw(&params, &HOMETOWN, &s, PvSnowState { covered: true });
    assert!(free > 0.0);
    assert!((covered - 0.1 * free).abs() < 1e-12);
}

#[test]
fn location_guard_has_no_reference_is_within_at_half_a_km_and_moved_at_three() {
    let at = |dlat_km: f64| GeoPosition {
        latitude_deg: HOMETOWN.latitude_deg + dlat_km / 111.195,
        longitude_deg: HOMETOWN.longitude_deg,
    };
    assert_eq!(location_guard(None, &HOMETOWN), LocationGuard::NoReference);
    match location_guard(Some(&HOMETOWN), &at(0.5)) {
        LocationGuard::Within { distance_km } => assert!((distance_km - 0.5).abs() < 0.01),
        other => panic!("{other:?}"),
    }
    match location_guard(Some(&HOMETOWN), &at(3.0)) {
        LocationGuard::Moved { distance_km } => assert!((distance_km - 3.0).abs() < 0.01),
        other => panic!("{other:?}"),
    }
}

#[test]
fn location_reference_from_lookup_needs_both_values_or_none() {
    let env = |pairs: &'static [(&'static str, &'static str)]| {
        move |k: &str| {
            pairs
                .iter()
                .find(|(n, _)| *n == k)
                .map(|(_, v)| v.to_string())
        }
    };
    assert_eq!(location_reference_from_lookup(&env(&[])), Ok(None));
    let both = location_reference_from_lookup(&env(&[
        (REFERENCE_LAT_ENV, "46.5"),
        (REFERENCE_LON_ENV, " 7.25 "),
    ]));
    assert_eq!(
        both,
        Ok(Some(GeoPosition {
            latitude_deg: 46.5,
            longitude_deg: 7.25
        }))
    );
    let half = location_reference_from_lookup(&env(&[(REFERENCE_LAT_ENV, "46.5")])).unwrap_err();
    assert!(half.contains(REFERENCE_LON_ENV), "{half}");
    let bad = location_reference_from_lookup(&env(&[
        (REFERENCE_LAT_ENV, "146.5"),
        (REFERENCE_LON_ENV, "7"),
    ]))
    .unwrap_err();
    assert!(bad.contains(REFERENCE_LAT_ENV), "{bad}");
}

#[test]
fn location_guard_same_state_ignores_the_distance() {
    let a = LocationGuard::Within { distance_km: 0.2 };
    assert!(a.same_state(&LocationGuard::Within { distance_km: 0.3 }));
    assert!(!a.same_state(&LocationGuard::Moved { distance_km: 3.0 }));
}

/// Cost measurement (pv-2026-12-27 task 2.6), not a pass/fail check: run with
/// `cargo test --release -p lab-forecast series_cost -- --ignored --nocapture`.
#[test]
#[ignore = "timing measurement, run by hand"]
fn series_cost_of_49_hourly_samples() {
    let start = utc(2026, 6, 21, 0, 0);
    let forecast = crate::weather::WeatherForecast {
        source_id: "bench".into(),
        location: HOMETOWN,
        fetched_at: start,
        samples: (0..49)
            .map(|h| {
                sample(
                    start + Duration::hours(h),
                    400.0,
                    Some(SkyCondition::PartlyCloudy),
                )
            })
            .collect(),
    };
    let params = west_roof();
    let runs = 200;
    let t = std::time::Instant::now();
    for _ in 0..runs {
        std::hint::black_box(crate::solar::weather_pv_forecast_series(
            &params,
            &forecast,
            PvSnowState::default(),
        ));
    }
    println!(
        "weather_pv_forecast_series, 49 samples: {:.3} ms per call",
        t.elapsed().as_secs_f64() * 1000.0 / f64::from(runs)
    );
}

#[test]
fn model_version_names_the_fits_behind_a_series() {
    assert_eq!(model_version(&[]), DEFAULT_FIT);
    assert_eq!(
        model_version(&["pv-2026-12-27", "pv-2026-12-27"]),
        "pv-2026-12-27"
    );
    assert_eq!(
        model_version(&["pv-2027-01-05", "pv-2026-12-27"]),
        "pv-2026-12-27+pv-2027-01-05"
    );
}

/// The model's output for fixed inputs on the default constants. The constants of a fit (a profile's
/// `fit:` block, and `DEFAULT_FIT` for the defaults) are only valid for the equations they were fitted
/// on, so a change to the equations must fail here: refit (experiments/pv_fit/README.md, "Refit and go
/// live"), give the new constants a new fit name, update `DEFAULT_*`, `DEFAULT_FIT` and these values.
#[test]
fn the_default_fit_still_gives_the_output_it_was_fitted_with() {
    let params = west_roof();
    let hours = [
        (utc(2026, 6, 21, 6, 0), 0.4, SkyCondition::PartlyCloudy),
        (utc(2026, 6, 21, 11, 0), 0.9, SkyCondition::Clear),
        (utc(2026, 6, 21, 15, 0), 0.7, SkyCondition::PartlyCloudy),
        (utc(2026, 12, 21, 11, 0), 0.3, SkyCondition::Overcast),
    ];
    let got: Vec<f64> = hours
        .iter()
        .map(|&(t, kt, sky)| kw(&params, &sample(t, ghi_at_index(t, kt), Some(sky))))
        .collect();
    let pinned = [
        0.895140570538867,
        6.777961249959634,
        4.595542559885776,
        0.6133059397277943,
    ];
    assert!(
        got.iter().zip(pinned).all(|(g, p)| (g - p).abs() < 1e-6),
        "the PV model's equations changed (output {got:?}, pinned {pinned:?}): refit and rename the fit, \
         see this test's doc"
    );
}
