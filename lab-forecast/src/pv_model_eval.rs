//! The fitter's door into the running PV model: `experiments/pv_fit` evaluates candidate constants
//! through this loop (binary `pv_model_eval`), so what is fitted is exactly `pv_model::hour_ac_kw`.
//!
//! Protocol, JSON lines on stdin and stdout:
//! - line 1: `{"location": {"latitude_deg": …, "longitude_deg": …}, "samples": [WeatherForecastSample, …]}`;
//! - every further line: one `weather:` block as JSON (the profile's field names), answered with one line
//!   `{"kw": [...]}` (snow-free mean AC kW per sample) or `{"error": "..."}`.
//!
//! Owns: the protocol. Must never: compute PV itself, or read a clock or a file.

use std::io::{BufRead, Write};

use serde::Deserialize;
use serde_json::json;

use crate::pv_model::{hour_ac_kw_under, POINTS_PER_HOUR};
use crate::pv_profile::WeatherPvConfig;
use crate::pv_snow::PvSnowState;
use crate::solar::{hour_clear_sky, HourClearSky};
use crate::weather::{GeoPosition, WeatherForecastSample};

#[derive(Deserialize)]
struct Samples {
    location: GeoPosition,
    samples: Vec<WeatherForecastSample>,
}

/// The samples with each hour's clear sky, computed once for every block evaluated on them.
pub struct Hours(Vec<(WeatherForecastSample, HourClearSky)>);

impl Hours {
    pub fn new(location: &GeoPosition, samples: Vec<WeatherForecastSample>) -> Self {
        Hours(
            samples
                .into_iter()
                .map(|s| {
                    let hour = hour_clear_sky(location, s.valid_at, POINTS_PER_HOUR);
                    (s, hour)
                })
                .collect(),
        )
    }

    /// Snow-free kW of every sample under one weather block.
    pub fn evaluate(&self, block: &WeatherPvConfig) -> Vec<f64> {
        let params = block.to_params();
        self.0
            .iter()
            .map(|(s, hour)| hour_ac_kw_under(&params, hour, s, PvSnowState::default()))
            .collect()
    }
}

/// Read the samples line, then answer every block line until the input ends. A bad samples line is an
/// error; a bad block line is answered with `{"error": …}` and the loop goes on.
pub fn run(input: impl BufRead, mut output: impl Write) -> Result<(), String> {
    let mut lines = input.lines();
    let first = lines
        .next()
        .ok_or("no samples line")?
        .map_err(|e| e.to_string())?;
    let Samples { location, samples } =
        serde_json::from_str(&first).map_err(|e| format!("samples line: {e}"))?;
    let hours = Hours::new(&location, samples);
    for line in lines {
        let line = line.map_err(|e| e.to_string())?;
        if line.trim().is_empty() {
            continue;
        }
        let answer = match serde_json::from_str::<WeatherPvConfig>(&line) {
            Ok(block) => json!({ "kw": hours.evaluate(&block) }),
            Err(e) => json!({ "error": format!("weather block: {e}") }),
        };
        writeln!(output, "{answer}").map_err(|e| e.to_string())?;
        output.flush().map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{Duration, TimeZone, Utc};

    #[test]
    fn run_answers_each_block_with_the_hour_model_and_refuses_a_bad_one() {
        let location = GeoPosition {
            latitude_deg: 46.9480,
            longitude_deg: 7.4474,
        };
        let start = Utc.with_ymd_and_hms(2026, 6, 21, 9, 0, 0).unwrap();
        let samples: Vec<WeatherForecastSample> = (0..3)
            .map(|h| WeatherForecastSample {
                valid_at: start + Duration::hours(h),
                age_h: 0,
                temperature_c: 20.0,
                ghi_w_m2: 300.0 + 100.0 * h as f64,
                wind_speed_kmh: Some(4.0),
                rain_prob_pct: None,
                new_snowfall_cm: None,
                sky_condition: None,
                irradiance_variability: None,
            })
            .collect();
        let block = r#"{"tilt_deg": 22, "azimuth_deg": 267, "rated_kwp": 14.1, "kt_mid": 0.45}"#;
        let input = format!(
            "{}\n{block}\n{{\"noct_c\": 45}}\n",
            json!({ "location": location, "samples": samples })
        );
        let mut out = Vec::new();
        run(input.as_bytes(), &mut out).unwrap();
        let answers: Vec<serde_json::Value> = String::from_utf8(out)
            .unwrap()
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect();
        assert_eq!(answers.len(), 2);
        // The loop's answer is `hour_ac_kw` itself, the sun computed once or not.
        let params = serde_json::from_str::<WeatherPvConfig>(block)
            .unwrap()
            .to_params();
        let expected: Vec<f64> = samples
            .iter()
            .map(|s| crate::pv_model::hour_ac_kw(&params, &location, s, PvSnowState::default()))
            .collect();
        let got: Vec<f64> = serde_json::from_value(answers[0]["kw"].clone()).unwrap();
        assert_eq!(got, expected);
        assert!(got.iter().all(|kw| *kw > 0.0));
        assert!(answers[1]["error"].as_str().unwrap().contains("noct_c"));
    }
}
