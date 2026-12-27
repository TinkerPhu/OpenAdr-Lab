use super::*;
use crate::pv_profile::WeatherPvConfig;
use chrono::TimeZone;
use serde_json::json;

const PREFIX: &str = "openadr-lab/forecast/hometown/pv_transform/reply/";
const BERN: GeoPosition = GeoPosition {
    latitude_deg: 46.948,
    longitude_deg: 7.4474,
};

fn south_roof() -> PvForecastParams {
    WeatherPvConfig::from_yaml("tilt_deg: 30.0\nazimuth_deg: 180.0\nrated_kwp: 10.0\n")
        .unwrap()
        .to_params()
}

fn hour(h: u32, ghi: Option<f64>) -> serde_json::Value {
    json!({ "valid_at": Utc.with_ymd_and_hms(2026, 6, 21, h, 0, 0).unwrap(), "ghi_w_m2": ghi,
            "temperature_c": 20.0, "symbol_id": 1 })
}

fn request(series: Vec<serde_json::Value>) -> Vec<u8> {
    serde_json::to_vec(
        &json!({ "v": 2, "request_id": "r1", "reply_to": format!("{PREFIX}hc"),
                                "series": series }),
    )
    .unwrap()
}

fn model(arrays: &[PvForecastParams], location: Option<GeoPosition>) -> PvTransformModel<'_> {
    PvTransformModel {
        arrays,
        model_version: "pv-weather-2",
        location,
        location_guard: LocationGuard::Within { distance_km: 0.0 },
    }
}

fn refused_with(payload: &[u8]) -> PvTransformError {
    match parse_pv_transform_request(payload, PREFIX) {
        Err(PvTransformRefusal::Answer { reply, reply_to }) => {
            assert_eq!(reply_to, format!("{PREFIX}hc"));
            match *reply {
                PvTransformReply::Error { error, .. } => error,
                other => panic!("expected an error reply, got {other:?}"),
            }
        }
        other => panic!("expected an error answer, got {other:?}"),
    }
}

#[test]
fn parse_pv_transform_request_reads_the_v2_body() {
    let r = parse_pv_transform_request(&request(vec![hour(10, Some(600.0))]), PREFIX).unwrap();
    assert_eq!(r.request_id, "r1");
    assert_eq!(r.series.len(), 1);
    assert_eq!(r.series[0].symbol_id, Some(1.0));
}

#[test]
fn parse_pv_transform_request_answers_nothing_to_a_foreign_reply_topic() {
    for reply_to in [
        "elsewhere/x",
        PREFIX,
        "openadr-lab/forecast/hometown/pv_transform/reply/#",
    ] {
        let payload = serde_json::to_vec(&json!({ "v": 2, "request_id": "r", "reply_to": reply_to,
                                                  "series": [] }))
        .unwrap();
        assert!(matches!(
            parse_pv_transform_request(&payload, PREFIX),
            Err(PvTransformRefusal::Unanswerable(_))
        ));
    }
    assert!(matches!(
        parse_pv_transform_request(b"not json", PREFIX),
        Err(PvTransformRefusal::Unanswerable(_))
    ));
}

#[test]
fn parse_pv_transform_request_refuses_a_bad_body_on_its_reply_topic() {
    assert_eq!(refused_with(&request(vec![])), PvTransformError::BadRequest);
    let long: Vec<_> = (0..73)
        .map(|i| {
            json!({ "valid_at": Utc.with_ymd_and_hms(2026, 6, 1, 0, 0, 0)
        .unwrap() + chrono::Duration::hours(i) })
        })
        .collect();
    assert_eq!(refused_with(&request(long)), PvTransformError::TooLarge);
    assert_eq!(
        refused_with(&request(vec![hour(11, None), hour(10, None)])),
        PvTransformError::BadRequest
    );
    let mut v1: serde_json::Value = serde_json::from_slice(&request(vec![hour(10, None)])).unwrap();
    v1["v"] = json!(1);
    assert_eq!(
        refused_with(&serde_json::to_vec(&v1).unwrap()),
        PvTransformError::BadRequest
    );
    let mut odd = hour(10, None);
    odd["symbol_id"] = json!(3.5);
    assert_eq!(
        refused_with(&request(vec![odd])),
        PvTransformError::BadRequest
    );
}

#[test]
fn pv_transform_hour_prefers_the_sky_condition_over_the_symbol() {
    let mut h: PvTransformHour = serde_json::from_value(hour(10, Some(500.0))).unwrap();
    assert_eq!(h.sample().unwrap().sky_condition, Some(SkyCondition::Clear));
    h.symbol_id = Some(-3.0);
    assert_eq!(
        h.sample().unwrap().sky_condition,
        Some(SkyCondition::PartlyCloudy)
    );
    h.sky_condition = Some(SkyCondition::Overcast);
    assert_eq!(
        h.sample().unwrap().sky_condition,
        Some(SkyCondition::Overcast)
    );
}

#[test]
fn pv_transform_is_the_live_series_for_each_hour() {
    let arrays = [south_roof()];
    let r = parse_pv_transform_request(
        &request(vec![
            hour(9, Some(500.0)),
            hour(10, Some(700.0)),
            hour(11, Some(800.0)),
        ]),
        PREFIX,
    )
    .unwrap();
    let PvTransformReply::Answer {
        series,
        model_version,
        constants_id: id,
        ..
    } = pv_transform(&model(&arrays, Some(BERN)), &r)
    else {
        panic!("expected an answer")
    };
    let live = weather_pv_forecast_series(
        &arrays[0],
        &WeatherForecast {
            source_id: "x".into(),
            location: BERN,
            fetched_at: r.series[0].valid_at,
            samples: r
                .series
                .iter()
                .filter_map(PvTransformHour::sample)
                .collect(),
        },
        PvSnowState::default(),
    );
    assert_eq!(model_version, "pv-weather-2");
    assert_eq!(id.len(), 8);
    for (slot, live) in series.iter().zip(&live) {
        assert_eq!(slot.kw, Some(live.forecast_ac_kw));
        assert!(slot.kw.unwrap() > 0.5);
    }
}

#[test]
fn pv_transform_sums_the_arrays_and_leaves_an_hour_without_input_null() {
    let one = [south_roof()];
    let two = [south_roof(), south_roof()];
    let r = parse_pv_transform_request(
        &request(vec![
            hour(10, Some(700.0)),
            hour(11, None),
            hour(12, Some(800.0)),
        ]),
        PREFIX,
    )
    .unwrap();
    let kw = |arrays| match pv_transform(&model(arrays, Some(BERN)), &r) {
        PvTransformReply::Answer { series, .. } => series.iter().map(|s| s.kw).collect::<Vec<_>>(),
        other => panic!("{other:?}"),
    };
    let (single, double) = (kw(&one), kw(&two));
    assert_eq!(single[1], None);
    assert_eq!(double[0].unwrap(), 2.0 * single[0].unwrap());
    assert_eq!(double[2].unwrap(), 2.0 * single[2].unwrap());
}

#[test]
fn pv_transform_is_not_ready_before_the_first_weather_message() {
    let arrays = [south_roof()];
    let r = parse_pv_transform_request(&request(vec![hour(10, Some(700.0))]), PREFIX).unwrap();
    assert!(matches!(
        pv_transform(&model(&arrays, None), &r),
        PvTransformReply::Error {
            error: PvTransformError::NotReady,
            ..
        }
    ));
}

#[test]
fn pv_transform_reply_has_the_agreed_wire_shape() {
    let arrays = [south_roof()];
    let r = parse_pv_transform_request(&request(vec![hour(10, None)]), PREFIX).unwrap();
    let wire = serde_json::to_value(pv_transform(&model(&arrays, Some(BERN)), &r)).unwrap();
    assert_eq!(wire["v"], 2);
    assert_eq!(wire["request_id"], "r1");
    assert_eq!(wire["location_guard"]["state"], "within");
    assert_eq!(wire["series"][0]["kw"], serde_json::Value::Null);
    let err = serde_json::to_value(PvTransformReply::error(
        "r2",
        PvTransformError::NotReady,
        "d",
    ))
    .unwrap();
    assert_eq!(
        err,
        json!({ "v": 2, "request_id": "r2", "error": "not_ready", "detail": "d" })
    );
}

#[test]
fn constants_id_changes_with_a_refit() {
    let a = south_roof();
    let mut b = a;
    b.performance_ratio += 0.01;
    assert_eq!(constants_id(&[a]), constants_id(&[a]));
    assert_ne!(constants_id(&[a]), constants_id(&[b]));
}
