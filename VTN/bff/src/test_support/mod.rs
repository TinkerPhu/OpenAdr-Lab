//! What a unit test needs to drive a BFF route through the real router (R-149): an `AppCtx` with
//! nothing live behind it, a command publisher that records instead of publishing, and one call
//! that sends a request and reads the JSON answer.
//!
//! "Nothing live": the VTN client points at a closed local port (building it connects to nothing;
//! a route that calls the VTN gets a connection error), the fleet store has no pool (the routes
//! that read it answer 503), and there is no fleet broker unless a test hands in a publisher.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use axum::body::Body;
use axum::http::{Method, Request, StatusCode};
use chrono::{DateTime, Utc};
use tower::ServiceExt;

use crate::fleet::VenLiveState;
use crate::fleet_command::CommandPublisher;
use crate::{cache::TtlCache, config::Config, vtn_client::VtnClient, AppCtx};

/// The retained messages a route published, in order: (topic, payload).
#[derive(Default)]
pub struct RecordedCommands(pub Mutex<Vec<(String, Vec<u8>)>>);

impl CommandPublisher for RecordedCommands {
    fn publish_retained(&self, topic: String, payload: Vec<u8>) -> Result<(), String> {
        self.0.lock().unwrap().push((topic, payload));
        Ok(())
    }
}

impl RecordedCommands {
    pub fn published(&self) -> Vec<(String, Vec<u8>)> {
        self.0.lock().unwrap().clone()
    }
}

/// A fixed instant for fleet messages, so nothing depends on the wall clock.
pub fn heard_at() -> DateTime<Utc> {
    DateTime::from_timestamp(1_760_000_000, 0).unwrap()
}

impl AppCtx {
    /// A context with no VTN, no fleet store and no fleet broker behind it.
    pub fn for_test() -> Self {
        let config = Config {
            listen_addr: "127.0.0.1:0".into(),
            // Port 9 (discard) on loopback: nothing listens, so a call fails fast.
            vtn_base_url: "http://127.0.0.1:9".into(),
            bl_client_id: "test".into(),
            bl_client_secret: "test".into(),
            cache_ttl_programs: 0,
            cache_ttl_events: 0,
            cache_ttl_vens: 0,
            cache_ttl_reports: 0,
            database_url: None,
            recorder_poll_secs: 60,
            fleet_objective_spacing_s: 0,
        };
        Self {
            business: VtnClient::new(
                config.vtn_base_url.clone(),
                config.bl_client_id.clone(),
                config.bl_client_secret.clone(),
            ),
            cache: Arc::new(TtlCache::new()),
            config: Arc::new(config),
            // A handle on a recorder that is not installed globally, so tests do not compete for it.
            metrics_handle: Arc::new(
                metrics_exporter_prometheus::PrometheusBuilder::new()
                    .build_recorder()
                    .handle(),
            ),
            recorder_status: Arc::new(Default::default()),
            fleet: Arc::new(tokio::sync::RwLock::new(BTreeMap::new())),
            fleet_status: Arc::new(tokio::sync::RwLock::new(Default::default())),
            fleet_store: Arc::new(tokio::sync::RwLock::new(None)),
            fleet_writer: None,
            fleet_commands: None,
            fleet_root: "openadr-lab".into(),
            steering: Arc::new(Default::default()),
        }
    }

    /// The same context with a fleet broker that records what it is sent.
    pub fn with_commands(mut self, publisher: Arc<RecordedCommands>) -> Self {
        self.fleet_commands = Some(publisher);
        self
    }

    /// The same context with this fleet state, as the ingest loop would have built it.
    pub async fn with_fleet(self, fleet: BTreeMap<String, VenLiveState>) -> Self {
        *self.fleet.write().await = fleet;
        self
    }
}

/// Send one request through the BFF's router (the routes `main` serves, without the layers) and
/// return the status and the JSON body (`Null` for an empty or non-JSON one).
pub async fn send(
    ctx: AppCtx,
    method: Method,
    uri: &str,
    body: Option<serde_json::Value>,
) -> (StatusCode, serde_json::Value) {
    let request = Request::builder().method(method).uri(uri);
    let request = match body {
        Some(json) => request
            .header("content-type", "application/json")
            .body(Body::from(json.to_string())),
        None => request.body(Body::empty()),
    }
    .unwrap();
    let response = crate::api_routes()
        .with_state(ctx)
        .oneshot(request)
        .await
        .unwrap();
    let status = response.status();
    let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .unwrap();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(serde_json::Value::Null),
    )
}
