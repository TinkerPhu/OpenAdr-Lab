use super::*;
use crate::entities::weather::GeoPosition;
use chrono::TimeZone;
use lab_forecast::forecast_payload::{PayloadMeta, SeriesGrid};

fn t(h: u32, m: u32) -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 12, 28, h, m, 0).unwrap()
}

fn weather(fetched_at: DateTime<Utc>, ghi: f64) -> WeatherForecast {
    WeatherForecast {
        source_id: format!("srf-{ghi}"),
        location: GeoPosition {
            latitude_deg: 47.0,
            longitude_deg: 8.0,
        },
        fetched_at,
        samples: vec![],
    }
}

fn pv(generated_at: DateTime<Utc>, kw: f64) -> ForecastPayload {
    ForecastPayload::pv_natural(
        PayloadMeta {
            generated_at,
            valid_until: generated_at + chrono::Duration::minutes(90),
            model_version: "pv-2026-12-27".into(),
            producer_id: "forecaster".into(),
            confidence: 0.8,
        },
        SeriesGrid {
            start: generated_at,
            step_s: 3600,
        },
        vec![kw],
    )
    .unwrap()
}

fn received(generated_at: DateTime<Utc>, kw: f64) -> ReceivedForecasts {
    let mut r = ReceivedForecasts::default();
    r.pv.insert("pv".into(), pv(generated_at, kw));
    r
}

fn pin_at_ten() -> ForecastPin {
    ForecastPin::hold(
        t(10, 0),
        t(12, 0),
        t(10, 0),
        Some(weather(t(9, 10), 1.0)),
        received(t(9, 30), 1.0),
    )
}

#[test]
fn weather_keeps_the_held_values_with_the_live_freshness() {
    let held = pin_at_ten().weather(Some(weather(t(10, 10), 2.0))).unwrap();
    assert_eq!(held.source_id, "srf-1", "the values held at pin time");
    assert_eq!(held.fetched_at, t(10, 10), "as fresh as the live feed");
}

#[test]
fn weather_goes_stale_with_a_silent_source() {
    let held = pin_at_ten().weather(None).unwrap();
    assert_eq!(held.fetched_at, t(9, 10));
}

#[test]
fn weather_passes_live_when_nothing_was_held() {
    let pin = ForecastPin::hold(t(10, 0), t(12, 0), t(10, 0), None, received(t(9, 30), 1.0));
    let live = pin.weather(Some(weather(t(10, 10), 2.0))).unwrap();
    assert_eq!(live.source_id, "srf-2");
}

#[test]
fn received_keeps_each_held_series_valid_as_long_as_its_successor() {
    let mut live = received(t(10, 30), 2.0);
    live.pv.insert("pv-east".into(), pv(t(10, 30), 3.0));
    let out = pin_at_ten().received(live);
    let held = &out.pv["pv"];
    assert_eq!(held.values, vec![1.0], "the held values");
    assert_eq!(
        held.valid_until,
        t(12, 0),
        "the live successor's valid_until"
    );
    assert_eq!(
        out.pv["pv-east"].values,
        vec![3.0],
        "a series not held passes live"
    );
}

#[test]
fn state_reports_the_pin_and_the_held_weathers_issue_time() {
    let s = pin_at_ten().state();
    assert!(s.pinned);
    assert_eq!(s.since, Some(t(10, 0)));
    assert_eq!(s.until, Some(t(12, 0)));
    assert_eq!(s.weather_issued_at, Some(t(9, 10)));
}
