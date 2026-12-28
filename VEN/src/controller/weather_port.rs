// WeatherForecastPort trait — the in-process seam between weather-consuming
// code (services, planner) and any weather data source (currently: an MQTT
// adapter, see `crate::weather`). Same ring as VtnPort/SolverPort.
// See docs/architecture/weather_forecast.md for the full architecture.

use async_trait::async_trait;

use crate::entities::weather::WeatherForecast;

#[async_trait]
pub trait WeatherForecastPort: Send + Sync {
    /// Latest known forecast, however it arrived. Never blocks on network
    /// I/O — reads a cached snapshot kept fresh by a background task.
    /// `None` when no forecast has ever been received (or no weather
    /// source is configured at all).
    async fn latest(&self) -> Option<WeatherForecast>;

    /// Whether the configured source is currently considered alive (R-52):
    /// for the MQTT adapter, a status-topic heartbeat seen within 2x the
    /// documented interval. `false` when no source is configured at all.
    /// Synchronous — reads an in-memory flag, never touches the network.
    fn is_alive(&self) -> bool;
}

/// The port every reader is given: the live port's forecast, or the one held while a forecast pin
/// is in force (`entities::forecast_pin`). `is_alive` stays the live source's: a pin holds values,
/// it does not make a dead source look alive.
pub struct PinnedWeather {
    live: std::sync::Arc<dyn WeatherForecastPort>,
    pin: crate::app_ctx::SharedForecastPin,
}

impl PinnedWeather {
    pub fn new(
        live: std::sync::Arc<dyn WeatherForecastPort>,
        pin: crate::app_ctx::SharedForecastPin,
    ) -> Self {
        Self { live, pin }
    }
}

#[async_trait]
impl WeatherForecastPort for PinnedWeather {
    async fn latest(&self) -> Option<WeatherForecast> {
        let live = self.live.latest().await;
        match self.pin.read().await.as_ref() {
            Some(pin) => pin.weather(live),
            None => live,
        }
    }

    fn is_alive(&self) -> bool {
        self.live.is_alive()
    }
}

/// No-op adapter: always returns `None`. The composition root wires this in
/// when no weather MQTT broker is configured, so every weather-dependent
/// consumer transparently falls back to its pre-existing non-weather
/// behavior without any `Option<Arc<dyn WeatherForecastPort>>` threading.
pub struct NoopWeatherPort;

#[async_trait]
impl WeatherForecastPort for NoopWeatherPort {
    async fn latest(&self) -> Option<WeatherForecast> {
        None
    }

    fn is_alive(&self) -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn noop_weather_port_always_returns_none() {
        let port = NoopWeatherPort;
        assert!(port.latest().await.is_none());
    }

    #[tokio::test]
    async fn pinned_weather_returns_the_held_forecast_while_pinned() {
        use crate::services::test_support::mock_weather_port::MockWeatherPort;
        let at =
            |h| chrono::TimeZone::with_ymd_and_hms(&chrono::Utc, 2026, 12, 28, h, 0, 0).unwrap();
        let forecast = |h, source: &str| WeatherForecast {
            source_id: source.into(),
            location: crate::entities::weather::GeoPosition {
                latitude_deg: 47.0,
                longitude_deg: 8.0,
            },
            fetched_at: at(h),
            samples: vec![],
        };
        let live = std::sync::Arc::new(MockWeatherPort::new().with_forecast(forecast(10, "new")));
        let pin: crate::app_ctx::SharedForecastPin = Default::default();
        let port = PinnedWeather::new(live, pin.clone());
        assert_eq!(port.latest().await.unwrap().source_id, "new");
        *pin.write().await = Some(crate::entities::forecast_pin::ForecastPin::hold(
            at(9),
            at(11),
            at(9),
            Some(forecast(9, "held")),
            Default::default(),
        ));
        let held = port.latest().await.unwrap();
        assert_eq!((held.source_id.as_str(), held.fetched_at), ("held", at(10)));
    }

    #[test]
    fn noop_weather_port_is_never_alive() {
        let port = NoopWeatherPort;
        assert!(!port.is_alive());
    }
}
