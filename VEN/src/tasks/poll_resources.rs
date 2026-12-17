//! The VTN poll for the resources the VEN only mirrors: programs and reports. One loop for both:
//! fetch, surface anything the VTN sent that was refused, store the rest on `AppState`, and back
//! off on failure. Each resource is declared as data (`ResourcePoll`: its name, its fetch, its
//! store); nothing here branches on which resource it is. Events have their own task
//! (`poll_events/`) because they also drive planning.
//!
//! Must never interpret what it fetched: it stores objects as the VTN sent them.

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

use anyhow::Result;
use chrono::{DateTime, Utc};
use metrics::counter;
use tracing::{error, info};

use crate::controller::vtn_port::{OadrProgram, OadrReport};
use crate::controller::wire_reject::FetchOutcome;
use crate::controller::VtnPort;
use crate::services::notify::{notify_wire_rejections, Notifier};
use crate::state::AppState;
use crate::tasks::backoff::{spawn_backoff_poll, Backoff};

type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// One mirrored resource: the name it carries in logs, metrics and `/health`, how it is fetched
/// from the VTN and where it is stored.
struct ResourcePoll<T> {
    resource: &'static str,
    fetch: for<'a> fn(&'a dyn VtnPort) -> BoxFuture<'a, Result<FetchOutcome<T>>>,
    store: for<'a> fn(&'a AppState, Vec<T>) -> BoxFuture<'a, ()>,
}

fn programs() -> ResourcePoll<OadrProgram> {
    fn fetch(vtn: &dyn VtnPort) -> BoxFuture<'_, Result<FetchOutcome<OadrProgram>>> {
        vtn.fetch_programs()
    }
    fn store(state: &AppState, items: Vec<OadrProgram>) -> BoxFuture<'_, ()> {
        Box::pin(state.set_programs(items))
    }
    ResourcePoll {
        resource: "programs",
        fetch,
        store,
    }
}

fn reports() -> ResourcePoll<OadrReport> {
    fn fetch(vtn: &dyn VtnPort) -> BoxFuture<'_, Result<FetchOutcome<OadrReport>>> {
        vtn.fetch_reports()
    }
    fn store(state: &AppState, items: Vec<OadrReport>) -> BoxFuture<'_, ()> {
        Box::pin(state.set_reports(items))
    }
    ResourcePoll {
        resource: "reports",
        fetch,
        store,
    }
}

/// One poll of `poll.resource`; returns how long to wait before the next one: `secs` after a
/// success, the backed-off delay after a failure.
async fn poll_once<T>(
    poll: &ResourcePoll<T>,
    vtn: &dyn VtnPort,
    state: &AppState,
    notifier: &Notifier,
    backoff: &mut Backoff,
    secs: u64,
    now: DateTime<Utc>,
) -> Duration {
    let resource = poll.resource;
    match (poll.fetch)(vtn).await {
        Ok(outcome) => {
            counter!("poll_success_total", "resource" => resource).increment(1);
            notify_wire_rejections(notifier, state, now, resource, &outcome).await;
            info!(resource, count = outcome.items.len(), "poll success");
            (poll.store)(state, outcome.items).await;
            backoff.on_success();
            Duration::from_secs(secs)
        }
        Err(e) => {
            counter!("poll_error_total", "resource" => resource).increment(1);
            error!(resource, "poll failed: {e:#}");
            backoff.on_failure()
        }
    }
}

/// Spawn the poll loop for one resource.
///
/// Poll interval follows `secs` on success; on failure it backs off exponentially (WP2.1, BL-03)
/// up to `secs * 30` capped at 900s, resetting to `secs` on the next success, so a healthy VTN
/// keeps the configured cadence and an unreachable one does not get hammered.
///
/// `startup_delay_s` (GB-09, WP2.5) is a one-time wait before the first poll: the fleet generator
/// staggers it per instance so N VENs do not all poll in lockstep.
fn spawn_resource_poll<T: Send + Sync + 'static>(
    poll: ResourcePoll<T>,
    state: AppState,
    vtn: Arc<dyn VtnPort>,
    secs: u64,
    startup_delay_s: u64,
    notifier: Notifier,
) -> tokio::task::JoinHandle<()> {
    let poll = Arc::new(poll);
    let backoff = Backoff::new(secs, secs.saturating_mul(30).min(900), 0);
    spawn_backoff_poll(startup_delay_s, backoff, move |backoff| {
        let (poll, state, vtn, notifier) =
            (poll.clone(), state.clone(), vtn.clone(), notifier.clone());
        Box::pin(async move {
            let delay = poll_once(
                &poll,
                vtn.as_ref(),
                &state,
                &notifier,
                backoff,
                secs,
                Utc::now(),
            )
            .await;
            tokio::time::sleep(delay).await;
        })
    })
}

/// Spawn the background poll that mirrors the VTN's programs.
pub(crate) fn spawn_program_poll(
    state: AppState,
    vtn: Arc<dyn VtnPort>,
    secs: u64,
    startup_delay_s: u64,
    notifier: Notifier,
) -> tokio::task::JoinHandle<()> {
    spawn_resource_poll(programs(), state, vtn, secs, startup_delay_s, notifier)
}

/// Spawn the background poll that mirrors the VTN's reports.
pub(crate) fn spawn_report_poll(
    state: AppState,
    vtn: Arc<dyn VtnPort>,
    secs: u64,
    startup_delay_s: u64,
    notifier: Notifier,
) -> tokio::task::JoinHandle<()> {
    spawn_resource_poll(reports(), state, vtn, secs, startup_delay_s, notifier)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::test_support::mock_vtn::MockVtn;

    fn program(id: &str) -> OadrProgram {
        OadrProgram {
            id: id.into(),
            programName: format!("{id}-name"),
            ..Default::default()
        }
    }

    fn report(id: &str) -> OadrReport {
        OadrReport {
            id: id.into(),
            reportName: None,
            extra: Default::default(),
        }
    }

    #[tokio::test]
    async fn poll_once_stores_programs_and_waits_the_configured_interval() {
        let mut vtn = MockVtn::new();
        vtn.programs = vec![program("p1"), program("p2")];
        let (state, notifier) = (AppState::new(), Notifier::new(None));
        let mut backoff = Backoff::new(30, 900, 0);

        let delay = poll_once(
            &programs(),
            &vtn,
            &state,
            &notifier,
            &mut backoff,
            30,
            Utc::now(),
        )
        .await;

        let stored: Vec<String> = state.programs().await.into_iter().map(|p| p.id).collect();
        assert_eq!(stored, ["p1", "p2"]);
        assert_eq!(delay, Duration::from_secs(30));
    }

    #[tokio::test]
    async fn poll_once_stores_reports_through_the_same_loop() {
        let mut vtn = MockVtn::new();
        vtn.reports = vec![report("r1")];
        let (state, notifier) = (AppState::new(), Notifier::new(None));
        let mut backoff = Backoff::new(60, 900, 0);

        let delay = poll_once(
            &reports(),
            &vtn,
            &state,
            &notifier,
            &mut backoff,
            60,
            Utc::now(),
        )
        .await;

        let stored: Vec<String> = state.reports().await.into_iter().map(|r| r.id).collect();
        assert_eq!(stored, ["r1"]);
        assert_eq!(delay, Duration::from_secs(60));
    }
}
