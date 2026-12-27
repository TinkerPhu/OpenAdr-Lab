//! PV array parameters of the weather-sourced forecast: geometry, the fitted model constants, the terrain
//! horizon, snow model, electrical rating. Pure data, declared once in the VEN profile; read by `pv_model`,
//! `solar` and `pv_snow`. The site position is not an array parameter: the sun is placed at the location
//! of the forecast being transformed (`pv_model::hour_ac_kw`).

use serde::Serialize;
use ts_rs::TS;

use crate::weather::SkyCondition;

/// PV array orientation: panel tilt (0°=horizontal, 90°=vertical) and panel azimuth (compass bearing the
/// panel faces, 0°=N/90°=E/180°=S/270°=W).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, TS)]
pub struct PvArrayGeometry {
    pub tilt_deg: f64,
    pub azimuth_deg: f64,
}

/// Snow-cover model parameters — see `entities::pv_snow` for the state
/// machine these drive.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, TS)]
pub struct PvSnowParams {
    /// New snowfall this hour above this amount triggers full coverage.
    pub snowfall_trigger_cm: f64,
    /// Temperature above which a covered panel is assumed to self-clear
    /// within the hour.
    pub clear_threshold_c: f64,
    /// Output fraction while covered — usually 0.0.
    pub covered_output_fraction: f64,
}

impl Default for PvSnowParams {
    fn default() -> Self {
        Self {
            snowfall_trigger_cm: 0.2,
            clear_threshold_c: 1.5,
            covered_output_fraction: 0.0,
        }
    }
}

/// The largest share of an hour's GHI that arrives as direct light, per sky condition (0..=1). The
/// actual share also rises with the clear-sky index (`PvModelConstants::kt_mid`, `kt_width`).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, TS)]
pub struct DirectShareBySky {
    pub clear: f64,
    pub mostly_clear: f64,
    pub partly_cloudy: f64,
    pub overcast: f64,
    /// Rain and thunderstorm.
    pub rain: f64,
    /// Fog, sleet, snow, an unknown code, or no sky condition at all.
    pub other: f64,
}

impl DirectShareBySky {
    /// The share for a sample's sky condition, clamped to 0..=1.
    pub fn for_condition(&self, sky: Option<SkyCondition>) -> f64 {
        let share = match sky {
            Some(SkyCondition::Clear) => self.clear,
            Some(SkyCondition::MostlyClear) => self.mostly_clear,
            Some(SkyCondition::PartlyCloudy) => self.partly_cloudy,
            Some(SkyCondition::Overcast) => self.overcast,
            Some(SkyCondition::Rain | SkyCondition::Thunderstorm) => self.rain,
            Some(
                SkyCondition::Fog
                | SkyCondition::Sleet
                | SkyCondition::Snow
                | SkyCondition::Unknown,
            )
            | None => self.other,
        };
        share.clamp(0.0, 1.0)
    }
}

/// The fitted constants of the hour model (`pv_model::hour_ac_kw`), besides rating and geometry.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, TS)]
pub struct PvModelConstants {
    /// Multiplies the isotropic sky-diffuse light on the panel (horizon and nearby obstructions take
    /// part of the sky).
    pub sky_diffuse_factor: f64,
    /// Ground reflectance seen by the tilted panel.
    pub albedo: f64,
    /// Clear-sky index at which the direct share reaches half its maximum.
    pub kt_mid: f64,
    /// Width of the direct share's rise around `kt_mid`.
    pub kt_width: f64,
    pub direct_share: DirectShareBySky,
}

/// Azimuth step of a horizon band: one band per 5°, 72 in all.
pub const HORIZON_STEP_DEG: f64 = 5.0;
pub const HORIZON_BANDS: usize = 72;

/// Obstacle elevation seen from the panel field in one 5° azimuth band `[5·i, 5·i + 5)`: below `low_deg`
/// the whole field is shaded, above `high_deg` none of it, linearly in between.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, TS)]
pub struct HorizonBand {
    pub low_deg: f64,
    pub high_deg: f64,
}

/// Obstacles in an azimuth sector that let part of the direct light through (trees: more in leaf in
/// July, less when bare in January, a smooth change between).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, TS)]
pub struct NearObstacles {
    pub from_azimuth_deg: f64,
    pub to_azimuth_deg: f64,
    pub transmittance_summer: f64,
    pub transmittance_winter: f64,
}

/// The terrain horizon of an array.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, TS)]
pub struct PvHorizon {
    #[ts(as = "Vec<HorizonBand>")]
    #[serde(serialize_with = "bands_as_list")]
    pub bands: [HorizonBand; HORIZON_BANDS],
    pub near_obstacles: Option<NearObstacles>,
}

/// serde serialises fixed arrays only up to 32 elements; the 72 bands go out as a list.
fn bands_as_list<S: serde::Serializer>(
    bands: &[HorizonBand; HORIZON_BANDS],
    s: S,
) -> Result<S::Ok, S::Error> {
    s.collect_seq(bands.iter())
}

/// Full parameter set for the weather-sourced PV forecast (`pv_model::hour_ac_kw`).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, TS)]
pub struct PvForecastParams {
    /// DC nameplate rating at STC (1000 W/m², 25°C cell temp).
    pub rated_kwp: f64,
    pub geometry: PvArrayGeometry,
    /// System losses: inverter conversion, wiring, soiling, mismatch —
    /// everything NOT already captured by rated_kwp (module efficiency).
    pub performance_ratio: f64,
    /// Percent power change per °C above 25°C cell temperature (negative).
    pub temp_coeff_pct_per_c: f64,
    /// Inverter AC clipping cap, if the AC rating is below rated_kwp.
    pub ac_limit_kw: Option<f64>,
    pub snow: PvSnowParams,
    pub model: PvModelConstants,
    /// `None`: a flat horizon.
    pub horizon: Option<PvHorizon>,
}
