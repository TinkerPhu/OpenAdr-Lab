//! Pinning the forecast inputs on the fleet's command (openspec `fleet-cockpit-freeze`): decides
//! what one `command/forecast_pin` payload asks for, and applies the answer to the one pin in
//! `AppState`, publishing the pin in force on the `forecast_pin` leaf. What a held input looks like
//! is `entities::forecast_pin`'s; the consumer in `tasks::fleet_command` only carries the answer out.

use chrono::{DateTime, Duration, Utc};
use lab_core::fleet_channel::{ForecastPinCommand, ForecastPinState, MAX_FORECAST_PIN_H};

use crate::controller::telemetry_port::TelemetryPort;
use crate::controller::WeatherForecastPort;
use crate::entities::forecast_pin::ForecastPin;
use crate::state::AppState;

/// What one `command/forecast_pin` payload asks this VEN to do.
#[derive(Debug, Clone, PartialEq)]
pub enum ForecastPinDecision {
    Pin(ForecastPinCommand),
    /// The command was withdrawn: use the live inputs again.
    Release,
    /// Nothing to do, and why.
    Ignore(&'static str),
    /// A readable command this VEN will not carry out, and why.
    Refused(String),
    Malformed(String),
}

/// Decide what to do with one payload.
///
/// `last_applied` is the `requested_at` of the last pin applied since start-up (the broker redelivers
/// the retained command after every reconnect). A command issued before `started_at` is a pin from
/// before a restart: the inputs it held are gone with the old process, so it is not re-applied with
/// whatever has arrived since.
pub fn decide_forecast_pin(
    payload: &[u8],
    last_applied: Option<DateTime<Utc>>,
    started_at: DateTime<Utc>,
    now: DateTime<Utc>,
) -> ForecastPinDecision {
    if payload.is_empty() {
        return ForecastPinDecision::Release;
    }
    let cmd = match serde_json::from_slice::<ForecastPinCommand>(payload) {
        Ok(cmd) => cmd,
        Err(e) => return ForecastPinDecision::Malformed(e.to_string()),
    };
    if Some(cmd.requested_at) == last_applied {
        return ForecastPinDecision::Ignore("pin already applied (broker redelivery)");
    }
    if cmd.requested_at < started_at {
        return ForecastPinDecision::Ignore("pin set before this VEN started; its inputs are gone");
    }
    if cmd.until <= now {
        return ForecastPinDecision::Ignore("pin already ended");
    }
    if cmd.until > now + Duration::hours(MAX_FORECAST_PIN_H) {
        return ForecastPinDecision::Refused(format!(
            "pin until {} is more than {MAX_FORECAST_PIN_H} h ahead",
            cmd.until
        ));
    }
    ForecastPinDecision::Pin(cmd)
}

/// Hold the live inputs as they are at `now` until `cmd.until`, and publish the pin.
pub async fn pin_forecasts(
    state: &AppState,
    live_weather: &dyn WeatherForecastPort,
    telemetry: &dyn TelemetryPort,
    cmd: &ForecastPinCommand,
    now: DateTime<Utc>,
) {
    let pin = ForecastPin::hold(
        now,
        cmd.until,
        cmd.requested_at,
        live_weather.latest().await,
        state.live_received_forecasts().await,
    );
    let reported = pin.state();
    state.set_forecast_pin(Some(pin)).await;
    telemetry.publish_forecast_pin(&reported);
}

/// End the pin and publish that none is in force. With `only`, only the pin that command set: an
/// expiry timer must not end a later pin.
pub async fn release_forecasts(
    state: &AppState,
    telemetry: &dyn TelemetryPort,
    only: Option<DateTime<Utc>>,
) {
    if let Some(requested_at) = only {
        if state.forecast_pin_requested_at().await != Some(requested_at) {
            return;
        }
    }
    state.set_forecast_pin(None).await;
    telemetry.publish_forecast_pin(&ForecastPinState::default());
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn t(h: u32, m: u32) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 12, 28, h, m, 0).unwrap()
    }

    fn body(until: DateTime<Utc>, requested_at: DateTime<Utc>) -> Vec<u8> {
        serde_json::to_vec(&ForecastPinCommand {
            until,
            requested_at,
        })
        .unwrap()
    }

    #[test]
    fn decide_forecast_pin_pins_a_new_command() {
        let d = decide_forecast_pin(&body(t(12, 0), t(10, 0)), None, t(8, 0), t(10, 0));
        assert!(matches!(d, ForecastPinDecision::Pin(c) if c.until == t(12, 0)));
    }

    #[test]
    fn decide_forecast_pin_releases_on_an_empty_payload() {
        assert_eq!(
            decide_forecast_pin(b"", None, t(8, 0), t(10, 0)),
            ForecastPinDecision::Release
        );
    }

    #[test]
    fn decide_forecast_pin_ignores_a_redelivery_and_a_pin_from_before_the_start() {
        let p = body(t(12, 0), t(10, 0));
        assert!(matches!(
            decide_forecast_pin(&p, Some(t(10, 0)), t(8, 0), t(10, 5)),
            ForecastPinDecision::Ignore(_)
        ));
        assert!(matches!(
            decide_forecast_pin(&p, None, t(10, 1), t(10, 5)),
            ForecastPinDecision::Ignore(_)
        ));
    }

    #[test]
    fn decide_forecast_pin_ignores_an_ended_pin_and_refuses_one_too_long() {
        assert!(matches!(
            decide_forecast_pin(&body(t(10, 0), t(9, 0)), None, t(8, 0), t(10, 0)),
            ForecastPinDecision::Ignore(_)
        ));
        assert!(matches!(
            decide_forecast_pin(&body(t(16, 1), t(10, 0)), None, t(8, 0), t(10, 0)),
            ForecastPinDecision::Refused(_)
        ));
    }

    #[test]
    fn decide_forecast_pin_reports_an_unreadable_payload() {
        assert!(matches!(
            decide_forecast_pin(b"{}", None, t(8, 0), t(10, 0)),
            ForecastPinDecision::Malformed(_)
        ));
    }
}
