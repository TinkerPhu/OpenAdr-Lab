//! `AppState` accessors for the forecasts received from the lab-forecaster (`lab_forecast::received_forecasts`):
//! written by the `forecast_feed` subscriber task, read per tick by the feed resolution and by the routes
//! that show where a series came from. While a forecast pin is in force the held series are returned
//! (`entities::forecast_pin`); the pin itself is kept here too.

use chrono::{DateTime, Utc};
use lab_core::fleet_channel::ForecastPinState;
use lab_forecast::received_forecasts::ReceivedForecasts;

use crate::entities::forecast_pin::ForecastPin;

use super::AppState;

impl AppState {
    /// The series to use: the live ones, or the held ones while a forecast pin is in force.
    pub async fn received_forecasts(&self) -> ReceivedForecasts {
        let live = self.live_received_forecasts().await;
        match self.forecast_pin.read().await.as_ref() {
            Some(pin) => pin.received(live),
            None => live,
        }
    }

    /// The series as last received, pin or not: what a new pin holds.
    pub async fn live_received_forecasts(&self) -> ReceivedForecasts {
        self.hems.read().await.received_forecasts.clone()
    }

    pub async fn set_forecast_pin(&self, pin: Option<ForecastPin>) {
        *self.forecast_pin.write().await = pin;
    }

    /// The pin in force, as the VEN reports it.
    pub async fn forecast_pin_state(&self) -> ForecastPinState {
        self.forecast_pin
            .read()
            .await
            .as_ref()
            .map(ForecastPin::state)
            .unwrap_or_default()
    }

    /// The command that set the pin in force, if any.
    pub async fn forecast_pin_requested_at(&self) -> Option<DateTime<Utc>> {
        self.forecast_pin
            .read()
            .await
            .as_ref()
            .map(|p| p.requested_at)
    }

    /// The base-load asset the received series belongs to (set once when the subscriber is wired).
    pub async fn set_received_base_load_asset(&self, asset_id: Option<String>) {
        self.hems.write().await.received_forecasts.base_load_asset = asset_id;
    }

    pub async fn apply_received_forecast(&self, key: &str, payload: &[u8], now: DateTime<Utc>) {
        self.hems
            .write()
            .await
            .received_forecasts
            .apply(key, payload, now);
    }
}
