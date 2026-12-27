//! The exogenous forecasts of a site and the contract they travel in.
//!
//! Owns: the PV forecast from weather (transposition, cell temperature, snow cover), the base-load
//! forecast learned from history, and the payload every forecast topic carries
//! (`docs/architecture/forecast_publication.md`). Reads: nothing itself; callers inject weather, measurements
//! and a `TickSource`. Must never: touch a clock, a socket or a file, or import a VEN type. The VEN
//! asset and the forecaster container both call these functions; neither keeps a copy.

pub mod base_load_learner;
pub mod confidence;
pub mod far_pv;
pub mod feed_topics;
pub mod forecast_payload;
pub mod measurement_wire;
pub mod pv_model;
pub mod pv_model_eval;
pub mod pv_params;
pub mod pv_profile;
pub mod pv_snow;
pub mod pv_snow_observation;
pub mod pv_transform;
pub mod received_forecasts;
pub mod received_pv;
pub mod solar;
pub mod srf_symbol;
pub mod weather;
pub mod weather_wire;
