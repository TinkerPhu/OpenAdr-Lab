//! A forecast pin: the forecast inputs this VEN holds still while the fleet runs an experiment
//! (openspec `fleet-cockpit-freeze`). Owns the rule of what a held input looks like: the values
//! held at pin time, with the freshness of the live feed, so a held forecast neither goes stale
//! while its source is healthy nor stays fresh after the source has died. Reads only the live
//! inputs it is given; never fetches anything and never decides when a pin starts or ends
//! (`services::forecast_pin` does).

use chrono::{DateTime, Utc};
use lab_core::fleet_channel::ForecastPinState;
use lab_forecast::forecast_payload::ForecastPayload;
use lab_forecast::received_forecasts::ReceivedForecasts;

use crate::entities::weather::WeatherForecast;

#[derive(Debug, Clone)]
pub struct ForecastPin {
    pub since: DateTime<Utc>,
    pub until: DateTime<Utc>,
    /// The command that set the pin, so an expiry only ends the pin it was set for.
    pub requested_at: DateTime<Utc>,
    weather: Option<WeatherForecast>,
    received: ReceivedForecasts,
}

impl ForecastPin {
    /// Hold `weather` and `received` (the live inputs at `since`) until `until`.
    pub fn hold(
        since: DateTime<Utc>,
        until: DateTime<Utc>,
        requested_at: DateTime<Utc>,
        weather: Option<WeatherForecast>,
        received: ReceivedForecasts,
    ) -> Self {
        Self {
            since,
            until,
            requested_at,
            weather,
            received,
        }
    }

    /// The weather forecast to use: the held one, as fresh as the newest live one; the live one when
    /// none was held.
    pub fn weather(&self, live: Option<WeatherForecast>) -> Option<WeatherForecast> {
        let Some(held) = &self.weather else {
            return live;
        };
        let mut out = held.clone();
        if let Some(live) = live {
            out.fetched_at = out.fetched_at.max(live.fetched_at);
        }
        Some(out)
    }

    /// The forecaster's series to use: each held one, valid as long as its live successor; a series
    /// that was not held passes through live. Rejections stay live, so a refused message still shows.
    pub fn received(&self, live: ReceivedForecasts) -> ReceivedForecasts {
        let mut out = live;
        for (array_id, held) in &self.received.pv {
            let kept = keep(held, out.pv.get(array_id));
            out.pv.insert(array_id.clone(), kept);
        }
        if let Some(held) = &self.received.base_load {
            out.base_load = Some(keep(held, out.base_load.as_ref()));
        }
        out
    }

    /// What the VEN reports on its `forecast_pin` leaf.
    pub fn state(&self) -> ForecastPinState {
        ForecastPinState {
            pinned: true,
            since: Some(self.since),
            until: Some(self.until),
            weather_issued_at: self.weather.as_ref().map(|w| w.fetched_at),
        }
    }
}

fn keep(held: &ForecastPayload, live: Option<&ForecastPayload>) -> ForecastPayload {
    let mut out = held.clone();
    if let Some(live) = live {
        out.valid_until = out.valid_until.max(live.valid_until);
    }
    out
}

#[cfg(test)]
#[path = "forecast_pin_tests.rs"]
mod tests;
