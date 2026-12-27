//! What the forecaster does with one incoming message, one clock tick, and the retained status of another
//! producer: the routing between the broker and `engine`, with no broker in it.
//!
//! Owns: topic -> action, the status that follows every recompute, and the single-producer decision.
//! Reads: what is handed in. Must never: read a clock or open a socket.

use chrono::{DateTime, Duration, Utc};
use lab_forecast::feed_topics::{
    measurement_topic, pv_transform_reply_prefix, pv_transform_request_topic,
    weather_forecast_topic,
};
use lab_forecast::forecast_payload::ForecastStatus;
use lab_forecast::measurement_wire::{parse_base_load_measurement, parse_pv_measurement};
use lab_forecast::pv_transform::{
    parse_pv_transform_request, PvTransformRefusal, PvTransformReply,
};
use lab_forecast::weather_wire::{parse_forecast_message, parse_three_hour_samples};

use crate::engine::{Engine, Publication};

/// The input topics the forecaster listens on.
#[derive(Debug, Clone, PartialEq)]
pub struct FeedTopics {
    pub weather_forecast: String,
    /// Only when some array's measurement is switched on in the profile.
    pub pv_measurement: Option<String>,
    /// Only when the profile switches the base-load measurement on.
    pub base_load_measurement: Option<String>,
    /// PV transform requests (always on: the transform needs only the PV arrays).
    pub pv_transform_request: String,
    /// The tree every PV transform reply goes to; a request naming another topic is not answered.
    pub pv_transform_reply_prefix: String,
}

impl FeedTopics {
    pub fn new(root: &str, site: &str, any_array_measured: bool, base_load_enabled: bool) -> Self {
        Self {
            weather_forecast: weather_forecast_topic(root, site),
            pv_measurement: any_array_measured.then(|| measurement_topic(root, site, "pv")),
            base_load_measurement: base_load_enabled
                .then(|| measurement_topic(root, site, "base_load")),
            pv_transform_request: pv_transform_request_topic(root, site),
            pv_transform_reply_prefix: pv_transform_reply_prefix(root, site),
        }
    }

    /// Every topic the forecaster subscribes to: the one list the subscription and the start log use.
    pub fn all(&self) -> Vec<&str> {
        std::iter::once(&self.weather_forecast)
            .chain(self.pv_measurement.as_ref())
            .chain(self.base_load_measurement.as_ref())
            .chain(std::iter::once(&self.pv_transform_request))
            .map(String::as_str)
            .collect()
    }
}

/// What came of one message.
#[derive(Debug, Default, PartialEq)]
pub struct Handled {
    /// Retained messages to publish now.
    pub publications: Vec<Publication>,
    /// A message that was refused, for the log.
    pub rejected: Option<String>,
    /// Answers to PV transform requests: published once, not retained.
    pub replies: Vec<Publication>,
    /// What was answered, for the log.
    pub answered: Option<String>,
}

/// Route one incoming message. A weather forecast triggers a recompute and the status; a measurement is
/// only remembered (it is read at the next recompute); anything else is ignored.
pub fn handle_message(
    engine: &mut Engine,
    feeds: &FeedTopics,
    topic: &str,
    payload: &[u8],
    now: DateTime<Utc>,
) -> Handled {
    if topic == feeds.weather_forecast {
        return match parse_forecast_message(payload) {
            Ok(forecast) => {
                // A far forecast that cannot be read costs only the far series, never the hourly one.
                let (samples_3h, far_rejected) = match parse_three_hour_samples(payload) {
                    Ok(samples_3h) => (samples_3h, None),
                    Err(reason) => (
                        Vec::new(),
                        rejected("weather forecast samples_3h", &reason).rejected,
                    ),
                };
                engine.on_weather(forecast, samples_3h);
                Handled {
                    publications: handle_tick(engine, now),
                    rejected: far_rejected,
                    ..Handled::default()
                }
            }
            Err(reason) => rejected("weather forecast", &reason),
        };
    }
    if feeds.pv_measurement.as_deref() == Some(topic) {
        return match parse_pv_measurement(payload) {
            Ok(reading) => {
                engine.on_pv_measurement(reading);
                Handled::default()
            }
            Err(reason) => rejected("PV measurement", &reason),
        };
    }
    if feeds.base_load_measurement.as_deref() == Some(topic) {
        return match parse_base_load_measurement(payload) {
            Ok(reading) => {
                engine.on_base_load_measurement(reading);
                Handled::default()
            }
            Err(reason) => rejected("base-load measurement", &reason),
        };
    }
    if topic == feeds.pv_transform_request {
        return answer_pv_transform(engine, feeds, payload);
    }
    Handled::default()
}

/// A PV transform request: computed by the engine, or refused on its own reply topic, or (without a
/// usable reply topic) only logged.
fn answer_pv_transform(engine: &Engine, feeds: &FeedTopics, payload: &[u8]) -> Handled {
    let (reply_to, reply) =
        match parse_pv_transform_request(payload, &feeds.pv_transform_reply_prefix) {
            Ok(request) => {
                let reply = engine.pv_transform(&request);
                (request.reply_to, reply)
            }
            Err(PvTransformRefusal::Answer { reply_to, reply }) => (reply_to, *reply),
            Err(PvTransformRefusal::Unanswerable(reason)) => {
                return rejected("PV transform request", &reason)
            }
        };
    let answered = match &reply {
        PvTransformReply::Answer {
            request_id, series, ..
        } => format!("PV transform {request_id}: {} hours answered", series.len()),
        PvTransformReply::Error {
            request_id, error, ..
        } => format!("PV transform {request_id}: refused ({error:?})"),
    };
    Handled {
        replies: vec![Publication {
            topic: reply_to,
            payload: serde_json::to_vec(&reply).expect("a reply serialises"),
        }],
        answered: Some(answered),
        ..Handled::default()
    }
}

fn rejected(what: &str, reason: &str) -> Handled {
    Handled {
        rejected: Some(format!("{what} rejected: {reason}")),
        ..Handled::default()
    }
}

/// The periodic recompute: the series, then the status that describes it.
pub fn handle_tick(engine: &mut Engine, now: DateTime<Utc>) -> Vec<Publication> {
    let mut publications = engine.recompute(now);
    publications.push(engine.status(now));
    publications
}

/// Refuse to start while another producer's retained status is live. `retained` is the payload found on
/// the status topic, if any; a status that cannot be read, is offline, or is older than `limit` does not
/// count, and neither does one of our own id (a restart).
pub fn check_single_producer(
    retained: Option<&[u8]>,
    own_producer_id: &str,
    now: DateTime<Utc>,
    limit: Duration,
) -> Result<(), String> {
    let Some(status) = retained.and_then(|bytes| ForecastStatus::parse(bytes).ok()) else {
        return Ok(());
    };
    if status.producer_id != own_producer_id && status.is_live(now, limit) {
        return Err(format!(
            "another producer ('{}') is live on this site (state {:?}, since {})",
            status.producer_id, status.state, status.generated_at
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::EngineSettings;
    use chrono::TimeZone;
    use lab_forecast::forecast_payload::{ForecastState, ForecastTopics, SnowState};
    use lab_forecast::pv_profile::pv_arrays_from_yaml;
    use lab_forecast::weather::{GeoPosition, WeatherForecast, WeatherForecastSample};

    const NOW: fn() -> DateTime<Utc> = || Utc.with_ymd_and_hms(2026, 6, 21, 12, 0, 0).unwrap();

    fn engine(measured: bool) -> Engine {
        let yaml = format!(
            "assets:\n  - type: pv\n    id: pv\n    rated_kw: 10.0\n    weather:\n      tilt_deg: 30.0\n      azimuth_deg: 180.0\n      rated_kwp: 10.0\n    measurement: {{enabled: {measured}}}\n"
        );
        Engine::new(EngineSettings {
            topics: ForecastTopics::new("openadr-lab", "hometown").unwrap(),
            arrays: pv_arrays_from_yaml(&yaml).unwrap(),
            producer_id: "fc-a".into(),
            location_reference: None,
            freshness: Duration::minutes(90),
            base_load_enabled: false,
        })
    }

    fn feeds() -> FeedTopics {
        FeedTopics::new("openadr-lab", "hometown", true, false)
    }

    fn weather_message(fetched_at: DateTime<Utc>) -> Vec<u8> {
        let first = Utc.with_ymd_and_hms(2026, 6, 21, 0, 0, 0).unwrap();
        let forecast = WeatherForecast {
            source_id: "test".into(),
            location: GeoPosition {
                latitude_deg: 46.9480,
                longitude_deg: 7.4474,
            },
            fetched_at,
            samples: (0..24)
                .map(|i| WeatherForecastSample {
                    valid_at: first + Duration::hours(i),
                    age_h: i as u32,
                    temperature_c: 20.0,
                    ghi_w_m2: 600.0,
                    wind_speed_kmh: None,
                    rain_prob_pct: None,
                    new_snowfall_cm: None,
                    sky_condition: None,
                    irradiance_variability: Some(0.0),
                })
                .collect(),
        };
        serde_json::to_vec(&forecast).unwrap()
    }

    #[test]
    fn feed_topics_listen_for_the_pv_measurement_only_when_one_is_configured() {
        assert_eq!(
            FeedTopics::new("openadr-lab", "hometown", true, false),
            FeedTopics {
                weather_forecast: "openadr-lab/weather/hometown/forecast".into(),
                pv_measurement: Some("openadr-lab/measurement/hometown/pv".into()),
                base_load_measurement: None,
                pv_transform_request: "openadr-lab/forecast/hometown/pv_transform/request".into(),
                pv_transform_reply_prefix: "openadr-lab/forecast/hometown/pv_transform/reply/"
                    .into(),
            }
        );
        assert_eq!(
            FeedTopics::new("openadr-lab", "hometown", false, false).pv_measurement,
            None
        );
    }

    #[test]
    fn feed_topics_all_lists_every_topic_subscribed_to() {
        let on = FeedTopics::new("openadr-lab", "hometown", true, true);
        assert_eq!(
            on.all(),
            vec![
                "openadr-lab/weather/hometown/forecast",
                "openadr-lab/measurement/hometown/pv",
                "openadr-lab/measurement/hometown/base_load",
                "openadr-lab/forecast/hometown/pv_transform/request",
            ]
        );
        let off = FeedTopics::new("openadr-lab", "hometown", false, false);
        assert_eq!(
            off.all(),
            vec![
                "openadr-lab/weather/hometown/forecast",
                "openadr-lab/forecast/hometown/pv_transform/request",
            ]
        );
    }

    #[test]
    fn a_weather_message_publishes_the_series_and_then_the_status() {
        let mut e = engine(false);
        let h = handle_message(
            &mut e,
            &feeds(),
            "openadr-lab/weather/hometown/forecast",
            &weather_message(NOW() - Duration::minutes(5)),
            NOW(),
        );
        let topics: Vec<&str> = h.publications.iter().map(|p| p.topic.as_str()).collect();
        assert_eq!(
            topics,
            [
                "openadr-lab/forecast/hometown/pv/pv/power_kw",
                "openadr-lab/forecast/hometown/pv/total/power_kw",
                "openadr-lab/forecast/hometown/status",
            ]
        );
        assert_eq!(h.rejected, None);
    }

    /// `weather_message` with a far forecast: `samples_3h` holding the given JSON entries.
    fn weather_message_with_far(fetched_at: DateTime<Utc>, samples_3h: &str) -> Vec<u8> {
        let mut message: serde_json::Value =
            serde_json::from_slice(&weather_message(fetched_at)).unwrap();
        message["samples_3h"] = serde_json::from_str(samples_3h).unwrap();
        serde_json::to_vec(&message).unwrap()
    }

    const FAR_ENTRY: &str = r#"[{ "valid_at": "2026-06-22T02:00:00Z", "period_h": 3, "age_h": 26,
        "temperature_C": 15.0, "irradiance_Wm2": 300.0, "sunshine_minh": 40.0, "snow_cmh": 0.0 }]"#;

    #[test]
    fn a_weather_message_with_a_far_forecast_publishes_the_far_series_after_the_total() {
        let mut e = engine(false);
        let h = handle_message(
            &mut e,
            &feeds(),
            "openadr-lab/weather/hometown/forecast",
            &weather_message_with_far(NOW() - Duration::minutes(5), FAR_ENTRY),
            NOW(),
        );
        let topics: Vec<&str> = h.publications.iter().map(|p| p.topic.as_str()).collect();
        assert_eq!(
            topics,
            [
                "openadr-lab/forecast/hometown/pv/pv/power_kw",
                "openadr-lab/forecast/hometown/pv/total/power_kw",
                "openadr-lab/forecast/hometown/pv_far/total/power_kw",
                "openadr-lab/forecast/hometown/status",
            ]
        );
        assert_eq!(h.rejected, None);
    }

    #[test]
    fn a_weather_message_with_a_bad_far_forecast_still_publishes_the_hourly_series() {
        let mut e = engine(false);
        let bad = FAR_ENTRY.replace("300.0", "-1.0");
        let h = handle_message(
            &mut e,
            &feeds(),
            "openadr-lab/weather/hometown/forecast",
            &weather_message_with_far(NOW() - Duration::minutes(5), &bad),
            NOW(),
        );
        assert!(h
            .publications
            .iter()
            .any(|p| p.topic == "openadr-lab/forecast/hometown/pv/total/power_kw"));
        assert!(h.publications.iter().all(|p| !p.topic.contains("pv_far")));
        assert!(h.rejected.unwrap().contains("samples_3h rejected"));
        assert_eq!(e.state(), ForecastState::Ok);
    }

    #[test]
    fn a_malformed_weather_message_is_rejected_and_publishes_nothing() {
        let mut e = engine(false);
        let h = handle_message(
            &mut e,
            &feeds(),
            "openadr-lab/weather/hometown/forecast",
            b"not json",
            NOW(),
        );
        assert!(h.publications.is_empty());
        assert!(h.rejected.unwrap().contains("parse error"));
        assert_eq!(e.state(), ForecastState::ColdStart);
    }

    #[test]
    fn a_measurement_is_remembered_and_publishes_nothing_until_the_next_recompute() {
        let mut e = engine(true);
        let h = handle_message(
            &mut e,
            &feeds(),
            "openadr-lab/measurement/hometown/pv",
            format!(
                r#"{{"power_kw": 2.5, "ts": "{}"}}"#,
                (NOW() - Duration::seconds(20)).to_rfc3339()
            )
            .as_bytes(),
            NOW(),
        );
        assert!(h.publications.is_empty());
        assert_eq!(h.rejected, None);
        let s = ForecastStatus::parse(&e.status(NOW()).payload).unwrap();
        assert_eq!(s.input_age_s["pv_measurement"], Some(20));
    }

    #[test]
    fn a_base_load_measurement_is_routed_to_the_learner_only_when_it_is_configured() {
        let mut e = engine(false);
        e.recompute(NOW());
        let topic = "openadr-lab/measurement/hometown/base_load";
        let body = format!(r#"{{"power_kw": 0.5, "ts": "{}"}}"#, NOW().to_rfc3339());
        let on = FeedTopics::new("openadr-lab", "hometown", false, true);
        assert_eq!(
            on.base_load_measurement.as_deref(),
            Some(topic),
            "the topic is listened to when the profile measures the base load"
        );
        assert_eq!(
            handle_message(&mut e, &on, topic, body.as_bytes(), NOW()),
            Handled::default()
        );
        let off = FeedTopics::new("openadr-lab", "hometown", false, false);
        assert_eq!(off.base_load_measurement, None);
        assert_eq!(
            handle_message(&mut e, &off, topic, body.as_bytes(), NOW()),
            Handled::default()
        );
        let bad = handle_message(&mut e, &on, topic, b"{}", NOW());
        assert!(bad.rejected.unwrap().contains("base-load measurement"));
    }

    #[test]
    fn a_malformed_measurement_is_rejected() {
        let mut e = engine(true);
        let h = handle_message(
            &mut e,
            &feeds(),
            "openadr-lab/measurement/hometown/pv",
            br#"{"power_kw": "high"}"#,
            NOW(),
        );
        assert!(h.rejected.is_some());
    }

    #[test]
    fn a_message_on_another_topic_is_ignored() {
        let mut e = engine(false);
        let h = handle_message(&mut e, &feeds(), "openadr-lab/other", b"{}", NOW());
        assert_eq!(h, Handled::default());
    }

    #[test]
    fn a_tick_without_weather_publishes_only_the_cold_start_status() {
        let mut e = engine(false);
        let pubs = handle_tick(&mut e, NOW());
        assert_eq!(pubs.len(), 1);
        let s = ForecastStatus::parse(&pubs[0].payload).unwrap();
        assert_eq!(s.state, ForecastState::ColdStart);
        assert_eq!(s.snow_state["pv"], SnowState::Unobserved);
    }

    #[test]
    fn a_tick_with_weather_republishes_the_series_and_the_status() {
        let mut e = engine(false);
        handle_message(
            &mut e,
            &feeds(),
            "openadr-lab/weather/hometown/forecast",
            &weather_message(NOW() - Duration::minutes(5)),
            NOW(),
        );
        let later = NOW() + Duration::minutes(15);
        let pubs = handle_tick(&mut e, later);
        assert_eq!(pubs.len(), 3);
        assert_eq!(
            ForecastStatus::parse(&pubs[2].payload)
                .unwrap()
                .generated_at,
            later
        );
    }

    fn status_bytes(producer: &str, state: ForecastState, at: DateTime<Utc>) -> Vec<u8> {
        let mut s = ForecastStatus::offline(producer, at);
        s.state = state;
        serde_json::to_vec(&s).unwrap()
    }

    #[test]
    fn the_guard_passes_when_nothing_is_retained() {
        assert!(check_single_producer(None, "fc-a", NOW(), Duration::minutes(90)).is_ok());
    }

    #[test]
    fn the_guard_refuses_a_live_status_of_another_producer() {
        let other = status_bytes("fc-b", ForecastState::Ok, NOW() - Duration::minutes(5));
        let err =
            check_single_producer(Some(&other), "fc-a", NOW(), Duration::minutes(90)).unwrap_err();
        assert!(err.contains("fc-b"), "{err}");
    }

    #[test]
    fn the_guard_passes_for_an_offline_a_stale_or_our_own_status() {
        let limit = Duration::minutes(90);
        let offline = status_bytes("fc-b", ForecastState::Offline, NOW());
        let stale = status_bytes("fc-b", ForecastState::Ok, NOW() - Duration::minutes(91));
        let own = status_bytes("fc-a", ForecastState::Ok, NOW());
        for retained in [offline, stale, own] {
            assert!(check_single_producer(Some(&retained), "fc-a", NOW(), limit).is_ok());
        }
    }

    #[test]
    fn the_guard_passes_for_a_retained_message_it_cannot_read() {
        assert!(check_single_producer(Some(b"{{"), "fc-a", NOW(), Duration::minutes(90)).is_ok());
    }

    fn transform_request(reply_to: &str) -> Vec<u8> {
        serde_json::to_vec(&serde_json::json!({
            "v": 2, "request_id": "r7", "reply_to": reply_to,
            "series": [
                { "valid_at": "2026-06-20T10:00:00Z", "ghi_w_m2": 700.0, "temperature_c": 20.0, "symbol_id": 1 },
                { "valid_at": "2026-06-20T11:00:00Z", "ghi_w_m2": null, "temperature_c": 20.0 },
            ]
        }))
        .unwrap()
    }

    const REPLY_TO: &str = "openadr-lab/forecast/hometown/pv_transform/reply/hc";

    fn reply_of(h: &Handled) -> serde_json::Value {
        assert_eq!(h.replies.len(), 1, "{h:?}");
        assert_eq!(h.replies[0].topic, REPLY_TO);
        assert!(
            h.publications.is_empty(),
            "a transform publishes nothing retained"
        );
        serde_json::from_slice(&h.replies[0].payload).unwrap()
    }

    #[test]
    fn a_pv_transform_request_is_answered_on_its_reply_topic_at_the_weathers_location() {
        let mut e = engine(false);
        handle_message(
            &mut e,
            &feeds(),
            &feeds().weather_forecast,
            &weather_message(NOW()),
            NOW(),
        );
        let h = handle_message(
            &mut e,
            &feeds(),
            &feeds().pv_transform_request,
            &transform_request(REPLY_TO),
            NOW(),
        );
        let reply = reply_of(&h);
        assert_eq!(reply["request_id"], "r7");
        assert_eq!(
            reply["model_version"],
            lab_forecast::pv_model::MODEL_VERSION
        );
        assert_eq!(reply["constants_id"].as_str().unwrap().len(), 8);
        assert_eq!(reply["location_guard"]["state"], "no_reference");
        assert!(reply["series"][0]["kw"].as_f64().unwrap() > 1.0);
        assert!(reply["series"][1]["kw"].is_null());
        assert!(h.answered.unwrap().contains("2 hours answered"));
    }

    #[test]
    fn a_pv_transform_request_before_any_weather_is_not_ready() {
        let mut e = engine(false);
        let h = handle_message(
            &mut e,
            &feeds(),
            &feeds().pv_transform_request,
            &transform_request(REPLY_TO),
            NOW(),
        );
        assert_eq!(reply_of(&h)["error"], "not_ready");
    }

    #[test]
    fn a_pv_transform_request_naming_a_foreign_topic_is_only_logged() {
        let mut e = engine(false);
        let h = handle_message(
            &mut e,
            &feeds(),
            &feeds().pv_transform_request,
            &transform_request("some/other/topic"),
            NOW(),
        );
        assert!(h.replies.is_empty());
        assert!(h
            .rejected
            .unwrap()
            .contains("PV transform request rejected"));
    }
}
