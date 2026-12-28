//! The PV settings a site declares once in the VEN profile YAML, read by the VEN and by the forecaster.
//!
//! Owns: `WeatherPvConfig` (the `weather:` block of a `type: pv` asset) and the one reader that lists a
//! profile's PV arrays with their forecast parameters and measurement switch. Reads: YAML text handed in.
//! Must never: open a file, or interpret anything of the profile besides its PV assets.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::pv_params::{
    DirectShareBySky, HorizonBand, NearObstacles, PvArrayGeometry, PvForecastParams, PvHorizon,
    PvModelConstants, PvSnowParams, HORIZON_BANDS,
};

/// The fit the default constants come from: an array without its own `fit` runs on it, and its series
/// carry this name. A refit renames it (`pv-YYYY-MM-DD`, `-b`, `-c`… for a second fit on one day).
pub const DEFAULT_FIT: &str = "pv-2026-12-27";

// Defaults of the model constants: ven-1's fit at the lab site (experiments/pv_fit/model_a.py,
// 2026-12-27, VEN/profiles/ven-1.yaml). For an array that was never fitted they are an assumption, not a
// measurement; the Weather page marks every constant taken from here.
const DEFAULT_PERFORMANCE_RATIO: f64 = 0.7384;
const DEFAULT_TEMP_COEFF_PCT_PER_C: f64 = -0.2801;
const DEFAULT_SKY_DIFFUSE_FACTOR: f64 = 0.7911;
const DEFAULT_ALBEDO: f64 = 0.2;
const DEFAULT_KT_MID: f64 = 0.4173;
const DEFAULT_KT_WIDTH: f64 = 0.0719;
const DEFAULT_DIRECT_SHARE: DirectShareBySky = DirectShareBySky {
    clear: 1.0,
    mostly_clear: 0.9274,
    partly_cloudy: 0.6805,
    overcast: 0.109,
    rain: 0.0,
    other: 0.0769,
};
const DEFAULT_SNOWFALL_TRIGGER_CM: f64 = 0.2;
const DEFAULT_CLEAR_THRESHOLD_C: f64 = 1.5;

/// YAML config for the weather-sourced PV forecast (`pv_model::hour_ac_kw` via
/// `solar::weather_pv_forecast_series`): the `weather:` block of a `type: pv` asset. Orientation and
/// rating are required; every model constant has a default (`defaulted_fields` names the ones taken).
/// Unknown fields are refused, so a retired one (`noct_c`, `latitude_deg`) fails loading by name. The
/// site position is not here: the sun is placed at the forecast's own location.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WeatherPvConfig {
    /// 0° = horizontal, 90° = vertical wall.
    pub tilt_deg: f64,
    /// Compass bearing the panel faces: 0°=N, 90°=E, 180°=S, 270°=W.
    pub azimuth_deg: f64,
    /// DC nameplate rating at STC (1000 W/m², 25°C cell temp).
    pub rated_kwp: f64,
    pub performance_ratio: Option<f64>,
    pub temp_coeff_pct_per_c: Option<f64>,
    #[serde(default)]
    pub ac_limit_kw: Option<f64>,
    pub snowfall_trigger_cm: Option<f64>,
    pub clear_threshold_c: Option<f64>,
    #[serde(default)]
    pub covered_output_fraction: f64,
    pub sky_diffuse_factor: Option<f64>,
    pub albedo: Option<f64>,
    pub kt_mid: Option<f64>,
    pub kt_width: Option<f64>,
    #[serde(default)]
    pub direct_share: DirectShareConfig,
    /// `None`: a flat horizon. Boxed: 72 bands make it larger than everything else in a profile entry.
    #[serde(default)]
    pub horizon: Option<Box<HorizonConfig>>,
    /// The fit these constants come from, named by its date (`pv-2026-12-27`; a second fit on the same
    /// day `pv-2026-12-27-b`). It is the `model_version` of the array's series, so a refit is told apart
    /// by its name. Absent: the defaults' fit, [`DEFAULT_FIT`].
    #[serde(default, deserialize_with = "fit_name")]
    pub fit: Option<String>,
}

/// Reads `fit:`, refusing a name that is not `pv-YYYY-MM-DD` with an optional `-a`..`-z`.
fn fit_name<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    let name = String::deserialize(d)?;
    if is_fit_name(&name) {
        Ok(Some(name))
    } else {
        Err(serde::de::Error::custom(format!(
            "fit '{name}' is not named by its date: pv-YYYY-MM-DD, or pv-YYYY-MM-DD-b for a second fit that day"
        )))
    }
}

/// `pv-YYYY-MM-DD`, optionally followed by `-` and one lowercase letter.
pub fn is_fit_name(name: &str) -> bool {
    let Some(rest) = name.strip_prefix("pv-").filter(|r| r.is_ascii()) else {
        return false;
    };
    let (date, suffix) = rest.split_at(rest.len().min(10));
    let date_ok = chrono::NaiveDate::parse_from_str(date, "%Y-%m-%d").is_ok()
        && date.len() == 10
        && date.as_bytes()[4] == b'-'
        && date.as_bytes()[7] == b'-';
    let suffix_ok = suffix.is_empty()
        || (suffix.len() == 2
            && suffix.starts_with('-')
            && suffix.as_bytes()[1].is_ascii_lowercase());
    date_ok && suffix_ok
}

/// The `direct_share:` block, each sky condition optional.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DirectShareConfig {
    pub clear: Option<f64>,
    pub mostly_clear: Option<f64>,
    pub partly_cloudy: Option<f64>,
    pub overcast: Option<f64>,
    pub rain: Option<f64>,
    pub other: Option<f64>,
}

/// The `horizon:` block: 72 lowest and 72 highest obstacle elevations (5° bands from north), and an
/// optional near-obstacle sector. Checked when read.
#[derive(Debug, Clone, Deserialize)]
#[serde(try_from = "HorizonYaml")]
pub struct HorizonConfig(pub PvHorizon);

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct HorizonYaml {
    low_deg: Vec<f64>,
    high_deg: Vec<f64>,
    #[serde(default)]
    near_obstacles: Option<NearObstaclesYaml>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NearObstaclesYaml {
    from_azimuth_deg: f64,
    to_azimuth_deg: f64,
    transmittance_summer: f64,
    transmittance_winter: f64,
}

impl TryFrom<HorizonYaml> for HorizonConfig {
    type Error = String;

    fn try_from(y: HorizonYaml) -> Result<Self, String> {
        if y.low_deg.len() != HORIZON_BANDS || y.high_deg.len() != HORIZON_BANDS {
            return Err(format!(
                "horizon: low_deg and high_deg need {HORIZON_BANDS} values each (5° bands from north), got {} and {}",
                y.low_deg.len(),
                y.high_deg.len()
            ));
        }
        let mut bands = [HorizonBand {
            low_deg: 0.0,
            high_deg: 0.0,
        }; HORIZON_BANDS];
        for (i, band) in bands.iter_mut().enumerate() {
            let (low_deg, high_deg) = (y.low_deg[i], y.high_deg[i]);
            if low_deg > high_deg {
                return Err(format!(
                    "horizon: band {i} ({}°) has low_deg {low_deg} above high_deg {high_deg}",
                    i * 5
                ));
            }
            *band = HorizonBand { low_deg, high_deg };
        }
        let near_obstacles = match y.near_obstacles {
            None => None,
            Some(n) => {
                for (name, t) in [
                    ("transmittance_summer", n.transmittance_summer),
                    ("transmittance_winter", n.transmittance_winter),
                ] {
                    if !(0.0..=1.0).contains(&t) {
                        return Err(format!(
                            "horizon: near_obstacles.{name} {t} is not in 0..=1"
                        ));
                    }
                }
                Some(NearObstacles {
                    from_azimuth_deg: n.from_azimuth_deg,
                    to_azimuth_deg: n.to_azimuth_deg,
                    transmittance_summer: n.transmittance_summer,
                    transmittance_winter: n.transmittance_winter,
                })
            }
        };
        Ok(HorizonConfig(PvHorizon {
            bands,
            near_obstacles,
        }))
    }
}

/// What the Weather page shows of one array's PV model: the model version, every constant in force,
/// and which of them are defaults (by their YAML names).
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
pub struct PvModelCard {
    pub model_version: String,
    pub params: PvForecastParams,
    pub defaulted: Vec<String>,
}

impl WeatherPvConfig {
    /// The name of the fit this array runs on: its `fit`, else the defaults' ([`DEFAULT_FIT`]).
    pub fn fit_name(&self) -> &str {
        self.fit.as_deref().unwrap_or(DEFAULT_FIT)
    }

    pub fn model_card(&self) -> PvModelCard {
        PvModelCard {
            model_version: self.fit_name().to_string(),
            params: self.to_params(),
            defaulted: self
                .defaulted_fields()
                .into_iter()
                .map(String::from)
                .collect(),
        }
    }

    /// Parses one `weather:` block (its YAML text), e.g. for a test that builds an array the way a
    /// profile does.
    pub fn from_yaml(yaml: &str) -> Result<Self, String> {
        serde_yaml::from_str(yaml).map_err(|e| format!("weather block: {e}"))
    }

    pub fn to_params(&self) -> PvForecastParams {
        let d = &self.direct_share;
        PvForecastParams {
            rated_kwp: self.rated_kwp,
            geometry: PvArrayGeometry {
                tilt_deg: self.tilt_deg,
                azimuth_deg: self.azimuth_deg,
            },
            performance_ratio: self.performance_ratio.unwrap_or(DEFAULT_PERFORMANCE_RATIO),
            temp_coeff_pct_per_c: self
                .temp_coeff_pct_per_c
                .unwrap_or(DEFAULT_TEMP_COEFF_PCT_PER_C),
            ac_limit_kw: self.ac_limit_kw,
            snow: PvSnowParams {
                snowfall_trigger_cm: self
                    .snowfall_trigger_cm
                    .unwrap_or(DEFAULT_SNOWFALL_TRIGGER_CM),
                clear_threshold_c: self.clear_threshold_c.unwrap_or(DEFAULT_CLEAR_THRESHOLD_C),
                covered_output_fraction: self.covered_output_fraction,
            },
            model: PvModelConstants {
                sky_diffuse_factor: self
                    .sky_diffuse_factor
                    .unwrap_or(DEFAULT_SKY_DIFFUSE_FACTOR),
                albedo: self.albedo.unwrap_or(DEFAULT_ALBEDO),
                kt_mid: self.kt_mid.unwrap_or(DEFAULT_KT_MID),
                kt_width: self.kt_width.unwrap_or(DEFAULT_KT_WIDTH),
                direct_share: DirectShareBySky {
                    clear: d.clear.unwrap_or(DEFAULT_DIRECT_SHARE.clear),
                    mostly_clear: d.mostly_clear.unwrap_or(DEFAULT_DIRECT_SHARE.mostly_clear),
                    partly_cloudy: d
                        .partly_cloudy
                        .unwrap_or(DEFAULT_DIRECT_SHARE.partly_cloudy),
                    overcast: d.overcast.unwrap_or(DEFAULT_DIRECT_SHARE.overcast),
                    rain: d.rain.unwrap_or(DEFAULT_DIRECT_SHARE.rain),
                    other: d.other.unwrap_or(DEFAULT_DIRECT_SHARE.other),
                },
            },
            horizon: self.horizon.as_ref().map(|h| h.0),
        }
    }

    /// The model constants this block leaves to their defaults, by their YAML names (shown on the
    /// Weather page next to the values).
    pub fn defaulted_fields(&self) -> Vec<&'static str> {
        let d = &self.direct_share;
        [
            ("performance_ratio", self.performance_ratio.is_none()),
            ("temp_coeff_pct_per_c", self.temp_coeff_pct_per_c.is_none()),
            ("snowfall_trigger_cm", self.snowfall_trigger_cm.is_none()),
            ("clear_threshold_c", self.clear_threshold_c.is_none()),
            ("sky_diffuse_factor", self.sky_diffuse_factor.is_none()),
            ("albedo", self.albedo.is_none()),
            ("kt_mid", self.kt_mid.is_none()),
            ("kt_width", self.kt_width.is_none()),
            ("direct_share.clear", d.clear.is_none()),
            ("direct_share.mostly_clear", d.mostly_clear.is_none()),
            ("direct_share.partly_cloudy", d.partly_cloudy.is_none()),
            ("direct_share.overcast", d.overcast.is_none()),
            ("direct_share.rain", d.rain.is_none()),
            ("direct_share.other", d.other.is_none()),
            ("horizon", self.horizon.is_none()),
        ]
        .into_iter()
        .filter_map(|(name, defaulted)| defaulted.then_some(name))
        .collect()
    }
}

/// One PV array of the profile, as the forecaster needs it.
#[derive(Debug, Clone, PartialEq)]
pub struct PvArraySettings {
    /// The PV asset id; the `<array_id>` of its forecast topic.
    pub id: String,
    /// The asset's own `rated_kw`, the scale the snow observation compares against.
    pub rated_kw: f64,
    pub params: PvForecastParams,
    /// The fit the array runs on (`WeatherPvConfig::fit_name`): its series' `model_version`.
    pub fit: String,
    /// Whether the profile switches the real PV measurement on for this array.
    pub measured: bool,
}

/// The PV arrays of a profile that declare a `weather:` block, in profile order. An array without one
/// cannot be forecast from weather and is not listed. A profile that is not YAML, or whose PV `weather:`
/// block is incomplete, is an error naming the cause.
pub fn pv_arrays_from_yaml(yaml: &str) -> Result<Vec<PvArraySettings>, String> {
    let doc: ProfileDoc =
        serde_yaml::from_str(yaml).map_err(|e| format!("profile is not readable: {e}"))?;
    let mut arrays = Vec::new();
    for asset in doc.assets.into_iter().filter(|a| a.kind == "pv") {
        let Some(weather) = asset.weather else {
            continue;
        };
        let cfg: WeatherPvConfig = serde_yaml::from_value(weather)
            .map_err(|e| format!("pv asset '{}': weather block: {e}", asset.id))?;
        arrays.push(PvArraySettings {
            id: asset.id,
            rated_kw: asset.rated_kw,
            params: cfg.to_params(),
            fit: cfg.fit_name().to_string(),
            measured: asset.measurement.enabled,
        });
    }
    Ok(arrays)
}

/// Whether the profile switches the real base-load measurement on (a `type: base_load` asset with
/// `measurement: {enabled: true}`); the forecaster then listens for it and publishes `base_load/power_kw`.
pub fn base_load_measured_from_yaml(yaml: &str) -> Result<bool, String> {
    let doc: ProfileDoc =
        serde_yaml::from_str(yaml).map_err(|e| format!("profile is not readable: {e}"))?;
    Ok(doc
        .assets
        .iter()
        .any(|a| a.kind == "base_load" && a.measurement.enabled))
}

/// Only the parts of the profile this reader interprets; every other key is ignored.
#[derive(Deserialize)]
struct ProfileDoc {
    #[serde(default)]
    assets: Vec<AssetEntry>,
}

#[derive(Deserialize)]
struct AssetEntry {
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    id: String,
    #[serde(default)]
    rated_kw: f64,
    weather: Option<serde_yaml::Value>,
    #[serde(default)]
    measurement: MeasurementSwitch,
}

/// An asset's real-measurement switch (`measurement:` in its profile entry); off by default.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct MeasurementSwitch {
    #[serde(default)]
    pub enabled: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    const WEATHER: &str = "    weather:
      tilt_deg: 22.0
      azimuth_deg: 267.0
      rated_kwp: 14.4
";

    #[test]
    fn pv_arrays_from_yaml_lists_the_arrays_with_a_weather_block() {
        let yaml = format!(
            "assets:\n  - type: battery\n    id: battery\n  - type: pv\n    id: pv\n    rated_kw: 14.4\n{WEATHER}    measurement: {{enabled: true}}\n  - type: pv\n    id: roof-2\n    rated_kw: 5.0\n{WEATHER}"
        );
        let arrays = pv_arrays_from_yaml(&yaml).unwrap();
        assert_eq!(arrays.len(), 2);
        assert_eq!(arrays[0].id, "pv");
        assert_eq!(arrays[0].rated_kw, 14.4);
        assert!(arrays[0].measured);
        assert_eq!(arrays[0].params.rated_kwp, 14.4);
        assert_eq!(arrays[0].fit, DEFAULT_FIT);
        assert_eq!(arrays[1].id, "roof-2");
        assert!(
            !arrays[1].measured,
            "measurement is off unless the profile switches it on"
        );
    }

    #[test]
    fn fit_name_is_the_blocks_fit_or_the_defaults_fit() {
        let block = "tilt_deg: 20.0\nazimuth_deg: 265.0\nrated_kwp: 14.1\n";
        let fitted = WeatherPvConfig::from_yaml(&format!("{block}fit: pv-2027-03-01-b\n")).unwrap();
        assert_eq!(fitted.fit_name(), "pv-2027-03-01-b");
        assert_eq!(fitted.model_card().model_version, "pv-2027-03-01-b");
        let defaults = WeatherPvConfig::from_yaml(block).unwrap();
        assert_eq!(defaults.fit_name(), DEFAULT_FIT);
        assert_eq!(defaults.model_card().model_version, DEFAULT_FIT);
    }

    #[test]
    fn a_fit_not_named_by_its_date_is_refused() {
        for bad in [
            "pv-model-2",
            "pv-2026-12-27b",
            "2026-12-27",
            "pv-2026-1-27",
            "pv-2026-12-27-B",
        ] {
            let yaml = format!("tilt_deg: 20.0\nazimuth_deg: 265.0\nrated_kwp: 14.1\nfit: {bad}\n");
            assert!(
                WeatherPvConfig::from_yaml(&yaml).is_err(),
                "{bad} was accepted"
            );
        }
    }

    #[test]
    fn pv_arrays_from_yaml_skips_an_array_without_a_weather_block() {
        let yaml = "assets:\n  - type: pv\n    id: pv\n    rated_kw: 10.0\n";
        assert!(pv_arrays_from_yaml(yaml).unwrap().is_empty());
    }

    #[test]
    fn pv_arrays_from_yaml_ignores_every_other_asset_and_unknown_fields() {
        let yaml = "site: x\nassets:\n  - type: ev\n    id: ev\n    capacity_kwh: 50\n    some_future_key: 1\n  - type: heater\n    id: h\n";
        assert!(pv_arrays_from_yaml(yaml).unwrap().is_empty());
    }

    #[test]
    fn pv_arrays_from_yaml_names_an_incomplete_weather_block() {
        let yaml = "assets:\n  - type: pv\n    id: pv\n    weather:\n      tilt_deg: 22.0\n";
        let err = pv_arrays_from_yaml(yaml).unwrap_err();
        assert!(err.contains("azimuth_deg"), "{err}");
    }

    #[test]
    fn pv_arrays_from_yaml_rejects_text_that_is_not_yaml() {
        assert!(pv_arrays_from_yaml("assets: [unclosed").is_err());
    }

    #[test]
    fn base_load_measured_from_yaml_follows_the_measurement_switch_of_the_base_load_asset() {
        let on = "assets:
  - type: base_load
    id: base_load
    measurement: {enabled: true}
";
        let off = "assets:
  - type: base_load
    id: base_load
";
        let pv_only = "assets:
  - type: pv
    id: pv
    measurement: {enabled: true}
";
        assert_eq!(base_load_measured_from_yaml(on), Ok(true));
        assert_eq!(base_load_measured_from_yaml(off), Ok(false));
        assert_eq!(
            base_load_measured_from_yaml(pv_only),
            Ok(false),
            "a PV switch is not a base-load one"
        );
        assert!(base_load_measured_from_yaml("assets: [unclosed").is_err());
    }

    const MINIMAL: &str = "tilt_deg: 30.0\nazimuth_deg: 180.0\nrated_kwp: 10.0\n";

    /// 72 values, `v` everywhere, as a YAML flow list.
    fn bands(v: f64) -> String {
        format!("[{}]", vec![v.to_string(); HORIZON_BANDS].join(", "))
    }

    #[test]
    fn weather_pv_config_with_only_orientation_and_rating_takes_every_default() {
        let cfg = WeatherPvConfig::from_yaml(MINIMAL).unwrap();
        let p = cfg.to_params();
        assert_eq!(p.performance_ratio, DEFAULT_PERFORMANCE_RATIO);
        assert_eq!(p.temp_coeff_pct_per_c, DEFAULT_TEMP_COEFF_PCT_PER_C);
        assert_eq!(p.ac_limit_kw, None);
        assert_eq!(p.snow.snowfall_trigger_cm, 0.2);
        assert_eq!(p.snow.clear_threshold_c, 1.5);
        assert_eq!(p.snow.covered_output_fraction, 0.0);
        assert_eq!(p.model.sky_diffuse_factor, DEFAULT_SKY_DIFFUSE_FACTOR);
        assert_eq!(p.model.albedo, DEFAULT_ALBEDO);
        assert_eq!(p.model.kt_mid, DEFAULT_KT_MID);
        assert_eq!(p.model.kt_width, DEFAULT_KT_WIDTH);
        assert_eq!(p.model.direct_share, DEFAULT_DIRECT_SHARE);
        assert_eq!(p.horizon, None, "no horizon declared: a flat one");
        let defaulted = cfg.defaulted_fields();
        assert_eq!(defaulted.len(), 15, "{defaulted:?}");
        assert!(defaulted.contains(&"horizon") && defaulted.contains(&"direct_share.rain"));
    }

    #[test]
    fn weather_pv_config_reads_a_fitted_block_with_its_horizon() {
        let yaml = format!(
            "{MINIMAL}performance_ratio: 0.78\ntemp_coeff_pct_per_c: -0.4\nsnowfall_trigger_cm: 0.5\nclear_threshold_c: 2.0\nsky_diffuse_factor: 0.7\nalbedo: 0.25\nkt_mid: 0.45\nkt_width: 0.1\ndirect_share: {{clear: 1.0, mostly_clear: 0.9, partly_cloudy: 0.7, overcast: 0.2, rain: 0.05, other: 0.5}}\nhorizon:\n  low_deg: {}\n  high_deg: {}\n  near_obstacles: {{from_azimuth_deg: 60, to_azimuth_deg: 200, transmittance_summer: 0.36, transmittance_winter: 0.19}}\n",
            bands(10.0),
            bands(12.0)
        );
        let cfg = WeatherPvConfig::from_yaml(&yaml).unwrap();
        let p = cfg.to_params();
        assert_eq!(p.performance_ratio, 0.78);
        assert_eq!(p.model.kt_mid, 0.45);
        assert_eq!(p.model.direct_share.rain, 0.05);
        let h = p.horizon.expect("declared");
        assert_eq!(
            h.bands[71],
            HorizonBand {
                low_deg: 10.0,
                high_deg: 12.0
            }
        );
        assert_eq!(h.near_obstacles.unwrap().transmittance_winter, 0.19);
        assert!(
            cfg.defaulted_fields().is_empty(),
            "{:?}",
            cfg.defaulted_fields()
        );
    }

    #[test]
    fn weather_pv_config_refuses_a_retired_field_by_name() {
        for retired in ["noct_c: 45.0", "latitude_deg: 46.9", "longitude_deg: 7.4"] {
            let err = WeatherPvConfig::from_yaml(&format!("{MINIMAL}{retired}\n")).unwrap_err();
            let name = retired.split(':').next().unwrap();
            assert!(err.contains(name), "{retired}: {err}");
        }
    }

    #[test]
    fn weather_pv_config_refuses_a_horizon_of_the_wrong_length_or_with_low_above_high() {
        let short = format!("{MINIMAL}horizon:\n  low_deg: [1, 2]\n  high_deg: [1, 2]\n");
        assert!(WeatherPvConfig::from_yaml(&short)
            .unwrap_err()
            .contains("72 values"));
        let inverted = format!(
            "{MINIMAL}horizon:\n  low_deg: {}\n  high_deg: {}\n",
            bands(5.0),
            bands(4.0)
        );
        assert!(WeatherPvConfig::from_yaml(&inverted)
            .unwrap_err()
            .contains("above high_deg"));
    }
}
