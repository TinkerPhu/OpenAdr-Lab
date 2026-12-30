mod assumed_tariff;
mod cache;
mod config;
mod db;
mod error;
mod fleet;
mod fleet_command;
mod fleet_history;
mod fleet_plan;
mod fleet_reactions;
mod fleet_service;
mod fleet_signals;
mod fleet_store;
mod plan_accuracy;
mod recorder;
mod replan_progress;
mod routes;
mod signal_effect;
mod signal_workbench;
mod steering_advice;
mod steering_event;
mod steering_flexibility;
mod steering_gap;
mod steering_limits;
mod steering_run;
mod steering_run_limits;
mod steering_run_log;
mod steering_run_store;
mod steering_shape;
#[cfg(test)]
mod steering_sql_tests;
mod steering_target;
#[cfg(test)]
mod test_support;
mod ven_targets;
mod vtn_client;

use axum::{
    extract::{Request, State},
    http::{HeaderName, Method},
    middleware::{self, Next},
    response::Response,
    routing::{delete, get, post, put},
    Router,
};
use metrics::{counter, histogram};
use metrics_exporter_prometheus::PrometheusBuilder;
use std::sync::Arc;
use std::time::Instant;
use tower_http::cors::{Any, CorsLayer};
use tower_http::request_id::{MakeRequestUuid, PropagateRequestIdLayer, SetRequestIdLayer};
use tower_http::trace::TraceLayer;
use tracing::info;

use cache::TtlCache;
use config::Config;
use vtn_client::VtnClient;

#[derive(Clone)]
pub struct AppCtx {
    /// The one VTN credential. 3.1's scope model lets a single business-layer
    /// client hold every scope the BFF needs, so the 3.0 dual-credential split
    /// (any-business + ven-manager) is gone.
    pub business: VtnClient,
    pub cache: Arc<TtlCache>,
    pub config: Arc<Config>,
    pub metrics_handle: Arc<metrics_exporter_prometheus::PrometheusHandle>,
    pub recorder_status: recorder::SharedRecorderStatus,
    /// The fleet's live state, as the VENs last published it.
    pub fleet: fleet::FleetState,
    pub fleet_status: Arc<tokio::sync::RwLock<fleet::FleetIngestStatus>>,
    /// The fleet's stored history, once its connection is up.
    pub fleet_store: fleet_store::SharedPool,
    /// The queue in front of it, for the count of samples it had to drop.
    pub fleet_writer: Option<fleet_store::TelemetryWriter>,
    /// Publishes the fleet's objective commands; `None` without a fleet broker.
    pub fleet_commands: Option<Arc<dyn fleet_command::CommandPublisher>>,
    /// The topic root the fleet lives under (`FLEET_MQTT_ROOT`).
    pub fleet_root: String,
    /// The steering advisor's one running task (openspec `fleet-steering-page`).
    pub steering: Arc<steering_run_store::SteeringRuntime>,
}

async fn metrics_middleware(State(_ctx): State<AppCtx>, req: Request, next: Next) -> Response {
    let method = req.method().to_string();
    let path = req.uri().path().to_string();
    let start = Instant::now();

    let response = next.run(req).await;

    let status = response.status().as_u16().to_string();
    let duration = start.elapsed().as_secs_f64();

    counter!("http_requests_total", "method" => method.clone(), "path" => path.clone(), "status" => status).increment(1);
    histogram!("http_request_duration_seconds", "method" => method, "path" => path)
        .record(duration);

    response
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .json()
        .with_env_filter(std::env::var("RUST_LOG").unwrap_or_else(|_| "info".into()))
        .init();

    let metrics_handle = PrometheusBuilder::new().install_recorder()?;

    let cfg = Config::from_env()?;
    info!("starting BFF on {}", cfg.listen_addr);

    let business = VtnClient::new(
        cfg.vtn_base_url.clone(),
        cfg.bl_client_id.clone(),
        cfg.bl_client_secret.clone(),
    );

    let recorder_status: recorder::SharedRecorderStatus = Arc::new(Default::default());

    // The live fleet feed (fleet-monitor phase 0 §7). Gated on
    // FLEET_MQTT_HOST exactly as the publishing side is: unset means this
    // deployment has no fleet feed, which is configuration rather than fault.
    let fleet_state: fleet::FleetState = Arc::new(tokio::sync::RwLock::new(Default::default()));
    let fleet_status: Arc<tokio::sync::RwLock<fleet::FleetIngestStatus>> =
        Arc::new(tokio::sync::RwLock::new(Default::default()));
    // The history behind that feed (D-7). Same gate as the recorder: with no
    // DATABASE_URL the live view still works, there is simply nothing to look
    // back at.
    let (telemetry_writer, fleet_store_pool) = match cfg.database_url.clone() {
        Some(url) => {
            let (writer, pool) = fleet_store::spawn(url);
            (Some(writer), pool)
        }
        None => (None, Arc::new(tokio::sync::RwLock::new(None))),
    };

    let fleet_config = fleet::FleetMqttConfig::from_env();
    let fleet_root = fleet_config
        .as_ref()
        .map_or_else(|| "openadr-lab".to_string(), |c| c.root.clone());
    let fleet_commands: Option<Arc<dyn fleet_command::CommandPublisher>> = match fleet_config {
        Some(cfg) => {
            tracing::info!(
                broker = %cfg.host,
                port = cfg.port,
                topic = %lab_core::fleet_channel::fleet_subscription(&cfg.root),
                "fleet ingest: subscribing"
            );
            fleet_status.write().await.enabled = true;
            let client = fleet::spawn_ingest(
                cfg,
                fleet_state.clone(),
                fleet_status.clone(),
                telemetry_writer.clone(),
            );
            Some(Arc::new(fleet_command::MqttCommandPublisher(client)))
        }
        None => {
            tracing::info!("fleet ingest: no FLEET_MQTT_HOST, not subscribing");
            None
        }
    };

    let ctx = AppCtx {
        business: business.clone(),
        cache: Arc::new(TtlCache::new()),
        config: Arc::new(cfg.clone()),
        metrics_handle: Arc::new(metrics_handle),
        recorder_status: recorder_status.clone(),
        fleet: fleet_state.clone(),
        fleet_status: fleet_status.clone(),
        fleet_store: fleet_store_pool,
        fleet_writer: telemetry_writer.clone(),
        fleet_commands,
        fleet_root,
        steering: Arc::new(Default::default()),
    };

    // Phase 1 (A-2): VTN recorder, gated on DATABASE_URL being set. Spawning
    // (rather than connecting inline here) means a DB/DNS problem — even at
    // startup — can never fail or delay the rest of the BFF: connection is
    // retried with backoff inside the spawned task (see recorder.rs, the
    // 2026-08-10 fix for the incident where a one-shot connect failure
    // permanently disabled the recorder for 9 days).
    if let Some(database_url) = cfg.database_url.clone() {
        recorder::spawn_recorder(
            database_url,
            business,
            cfg.recorder_poll_secs,
            recorder_status,
        );
    } else {
        info!("DATABASE_URL not set — VTN recorder disabled");
    }

    let cors = cors_layer();

    let x_request_id = HeaderName::from_static("x-request-id");

    let app = api_routes()
        .route_layer(middleware::from_fn_with_state(
            ctx.clone(),
            metrics_middleware,
        ))
        .with_state(ctx)
        .layer(PropagateRequestIdLayer::new(x_request_id.clone()))
        .layer(TraceLayer::new_for_http())
        .layer(SetRequestIdLayer::new(x_request_id, MakeRequestUuid))
        .layer(cors);

    let listener = tokio::net::TcpListener::bind(&cfg.listen_addr).await?;
    info!("BFF listening on {}", cfg.listen_addr);
    axum::serve(listener, app).await?;
    Ok(())
}

/// Any origin may call the BFF: it serves the lab's own UI on the lab network.
fn cors_layer() -> CorsLayer {
    CorsLayer::new()
        .allow_origin(Any)
        .allow_methods([Method::GET, Method::POST, Method::PUT, Method::DELETE])
        .allow_headers(Any)
}

/// Every route the BFF serves, before state and layers. Kept out of `main` so adding a route does
/// not grow a function that is already past the duplication ratchet's 100 lines.
/// The VTN's own objects, passed through with the business credential: programs, events, VENs
/// (and their tags) and reports.
fn vtn_object_routes() -> Router<AppCtx> {
    Router::new()
        .route(
            "/api/programs",
            get(routes::programs::get_programs).post(routes::programs::create_program),
        )
        .route(
            "/api/programs/:id",
            put(routes::programs::update_program).delete(routes::programs::delete_program),
        )
        .route(
            "/api/events",
            get(routes::events::get_events).post(routes::events::create_event),
        )
        .route(
            "/api/events/:id",
            put(routes::events::update_event).delete(routes::events::delete_event),
        )
        .route("/api/vens", get(routes::vens::get_vens))
        .route("/api/vens/:id", delete(routes::vens::delete_ven))
        .route("/api/vens/:id/tags", put(routes::vens::put_ven_tags))
        .route("/api/reports", get(routes::reports::get_reports))
}

fn api_routes() -> Router<AppCtx> {
    Router::new()
        .route("/api/health", get(routes::health::health))
        .merge(vtn_object_routes())
        // The fleet's live state (phase 0 §7). Historical series arrive with
        // the telemetry store; this is what a dashboard opens with.
        .route("/api/fleet/power", get(routes::fleet::fleet_power))
        .route("/api/fleet/reactions", get(routes::fleet::fleet_reactions))
        .route("/api/fleet/signals", get(routes::fleet::fleet_signals))
        .route("/api/fleet/plan", get(routes::fleet::fleet_plan))
        .route(
            "/api/fleet/assumed-tariffs",
            get(routes::fleet::fleet_assumed_tariffs),
        )
        .route("/api/fleet/service", get(routes::fleet::fleet_service))
        // The signal workbench: wire facts per payload type, and drafts resolved by
        // the receivers' own interval rule.
        .route("/api/signals/registry", get(routes::signals::registry))
        .route("/api/signals/preview", post(routes::signals::preview))
        // The fleet's objective (openspec `opportunistic-objective` D10): command one VEN or all.
        .route(
            "/api/fleet/objective",
            put(routes::fleet_objective::put_fleet_objective),
        )
        .route(
            "/api/fleet/vens/:ven/objective",
            put(routes::fleet_objective::put_ven_objective),
        )
        .route(
            "/api/fleet/vens/:ven/plan",
            get(routes::fleet::get_ven_plan),
        )
        // The steering page (openspec `fleet-steering-page`): the target curve and its gap.
        .route(
            "/api/steering/target",
            get(routes::steering::get_target).put(routes::steering::put_target),
        )
        .route(
            "/api/steering/target/from-plan",
            post(routes::steering::target_from_plan),
        )
        .route("/api/steering/gap", get(routes::steering::get_gap))
        .route(
            "/api/steering/flexibility",
            get(routes::steering::get_flexibility),
        )
        .route("/api/steering/effect", get(routes::steering::get_effect))
        .route(
            "/api/steering/runs",
            post(routes::steering_runs::post_run).get(routes::steering_runs::get_runs),
        )
        .route(
            "/api/steering/runs/:id/csv",
            get(routes::steering_runs::get_run_csv),
        )
        .route(
            "/api/steering/runs/current",
            get(routes::steering_runs::get_current),
        )
        .route(
            "/api/steering/runs/current/accept",
            post(routes::steering_runs::post_accept),
        )
        .route(
            "/api/steering/runs/current/auto",
            post(routes::steering_runs::post_auto),
        )
        .route(
            "/api/steering/runs/current/stop",
            post(routes::steering_runs::post_stop),
        )
        .route(
            "/api/steering/runs/current/undo",
            post(routes::steering_runs::post_undo),
        )
        .route(
            "/api/fleet/plan-accuracy",
            get(routes::steering::get_plan_accuracy),
        )
        .route("/api/reports/:id", delete(routes::reports::delete_report))
        .route("/api/metrics", get(routes::metrics::get_metrics))
}
