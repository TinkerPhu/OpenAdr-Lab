//! PV array parameters for tests, built the way a profile builds them: from the `weather:` block's YAML
//! through `WeatherPvConfig`, never by hand (asset-competence-assurance: fixtures build assets from the
//! real asset). Owns nothing else.

use crate::profile::weather_pv::WeatherPvConfig;
use lab_forecast::pv_params::PvForecastParams;

/// The parameters of a `weather:` block given as YAML (e.g. `"tilt_deg: 30\nazimuth_deg: 180\nrated_kwp: 10\n"`).
pub fn pv_params_from_weather_yaml(yaml: &str) -> PvForecastParams {
    WeatherPvConfig::from_yaml(yaml)
        .expect("a test's weather block must parse")
        .to_params()
}

/// A 10 kWp south roof at 30°, every model constant at its default.
pub fn south_roof_10_kwp() -> PvForecastParams {
    pv_params_from_weather_yaml("tilt_deg: 30.0\nazimuth_deg: 180.0\nrated_kwp: 10.0\n")
}
