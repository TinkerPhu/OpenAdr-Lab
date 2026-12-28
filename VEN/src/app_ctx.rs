//! `AppCtx` — everything the routes may use, built once in `boot/serve.rs` at startup. Split out
//! of `main.rs` (file-size cap); still re-exported there as `crate::AppCtx`.
//!
//! No handler takes the whole of it (R-110). Each part has a type of its own and an
//! `impl FromRef<AppCtx>`, so a handler extracts exactly the parts it uses
//! (`State(state): State<AppState>, State(roster): State<Roster>`) and its signature says what it
//! can reach.

use std::collections::HashMap;
use std::sync::Arc;

use axum::extract::FromRef;
use tokio::sync::RwLock;

use crate::assets::ControlDescriptor;
use crate::entities::asset::PlanTriggerSignal;
use crate::planner_events::PlannerEventTx;
use crate::state::AppState;
use crate::{controller, services};

pub type MetricsHandle = Arc<metrics_exporter_prometheus::PrometheusHandle>;
pub type PlanTriggerTx = Arc<tokio::sync::watch::Sender<PlanTriggerSignal>>;
/// Pre-computed simulator schema (asset → control descriptors), built once at startup from the
/// profile, so a route reads it without the raw `Profile` type or any lock.
pub type SimSchema = Arc<HashMap<String, Vec<ControlDescriptor>>>;
/// The VTN through its port (submit or update a report, read the token's expiry).
pub type Vtn = Arc<dyn controller::VtnPort>;
/// The asset roster through its port (add/cancel a shiftable load, reset/configure an asset).
pub type Roster = Arc<dyn controller::SimRosterPort>;
/// Site headroom / capacity-curve computations through their port.
pub type Headroom = Arc<dyn controller::HeadroomPort>;
/// What the asset routes read about the simulated assets, as plain data.
pub type SimRead = Arc<dyn controller::SimReadPort>;
pub type ActiveObjective = Arc<RwLock<crate::entities::objective_setting::ObjectiveSetting>>;
/// Persistent history store (Phase 1, A-1) — `None` when `profile.history.enabled` is false or the
/// store failed to open.
pub type History = Option<Arc<dyn controller::HistoryPort>>;
/// WP4.2 (BL-19): per-asset user-settings persistence (comfort curves).
pub type Settings = Option<Arc<dyn controller::SettingsPort>>;
/// Fleet telemetry publisher, so `/health` can say whether the live feed reaches the broker.
/// `NoTelemetry` when this VEN does not publish.
pub type Telemetry = Arc<dyn controller::telemetry_port::TelemetryPort>;
/// The one forecast pin (`entities::forecast_pin`), shared by `AppState` and the `PinnedWeather` port.
pub type SharedForecastPin = Arc<RwLock<Option<crate::entities::forecast_pin::ForecastPin>>>;
/// Weather forecast plugin port (docs/architecture/weather_forecast.md). Always present —
/// `NoopWeatherPort` when no MQTT broker is configured.
pub type Weather = Arc<dyn controller::WeatherForecastPort>;
/// Each PV array's weather-forecast params, by asset id (weather-forecast-visibility, W5b). Empty
/// when no array has a `weather:` block — the `/weather` route's `derived` map is empty then,
/// not an error.
pub type WeatherPvParams = crate::entities::asset_params::PvWeatherParams;

/// The PV model as the Weather page shows it: each array's model card, and the position the constants
/// were fitted at for the location guard (`None`: the host declares none).
#[derive(Clone, Default)]
pub struct PvModelInfo {
    pub cards: std::collections::BTreeMap<String, lab_forecast::pv_profile::PvModelCard>,
    pub fit_reference: Option<crate::entities::weather::GeoPosition>,
}

/// Real-measurement MQTT feeds (real-measurement-mqtt). The ports are always present —
/// `NoopMeasurementPort` when no broker is configured for a signal.
#[derive(Clone)]
pub struct MeasurementFeeds {
    pub pv: Arc<dyn controller::MeasurementPort>,
    /// The PV asset the feed measures (its profile `measurement.enabled`); `None`: disabled.
    pub pv_asset: Option<String>,
    pub base_load: Arc<dyn controller::MeasurementPort>,
    pub base_load_asset: Option<String>,
}

/// The site's physical grid import/export rating (`profile.grid`), the same clamp the tick
/// applies to its capacity curves — carried as primitives so `GET /flexibility/capacity?start=`
/// clamps identically without `routes/` importing `crate::profile`.
#[derive(Clone, Copy)]
pub struct GridRating {
    pub max_import_kw: f64,
    pub max_export_kw: f64,
}

/// R-59: VTN-communication-loss curtailment debounce window, seconds. `None` when the profile has
/// no `comms_loss:` section — `/health`/`/vtn/status` report `comms_loss_active: false` then. Only
/// the primitive is carried (not `CommsLossConfig`): `routes/` may not import `crate::profile`.
#[derive(Clone, Copy)]
pub struct CommsLoss {
    pub debounce_s: Option<u64>,
}

#[derive(Clone)]
pub struct AppCtx {
    pub state: AppState,
    pub vtn: Vtn,
    pub metrics_handle: MetricsHandle,
    pub trigger_tx: PlanTriggerTx,
    pub sim_schema: SimSchema,
    pub roster: Roster,
    pub headroom: Headroom,
    pub sim_read: SimRead,
    pub active_objective: ActiveObjective,
    pub planner_event_tx: PlannerEventTx,
    pub history: History,
    /// WP4.3 (BL-20): notification fan-out (ring + SSE broadcast + persistence).
    pub notifier: services::notify::Notifier,
    pub settings: Settings,
    pub telemetry: Telemetry,
    pub weather: Weather,
    pub weather_pv_params: WeatherPvParams,
    pub pv_model: PvModelInfo,
    pub measurements: MeasurementFeeds,
    pub comms_loss: CommsLoss,
    pub grid_rating: GridRating,
}

/// One `FromRef<AppCtx>` per part: the part a handler names is all it gets.
macro_rules! parts {
    ($($field:ident: $ty:ty),* $(,)?) => {
        $(impl FromRef<AppCtx> for $ty {
            fn from_ref(ctx: &AppCtx) -> Self {
                ctx.$field.clone()
            }
        })*
    };
}

parts! {
    state: AppState,
    vtn: Vtn,
    metrics_handle: MetricsHandle,
    trigger_tx: PlanTriggerTx,
    sim_schema: SimSchema,
    roster: Roster,
    headroom: Headroom,
    sim_read: SimRead,
    active_objective: ActiveObjective,
    planner_event_tx: PlannerEventTx,
    history: History,
    notifier: services::notify::Notifier,
    settings: Settings,
    telemetry: Telemetry,
    weather: Weather,
    weather_pv_params: WeatherPvParams,
    pv_model: PvModelInfo,
    measurements: MeasurementFeeds,
    comms_loss: CommsLoss,
    grid_rating: GridRating,
}
