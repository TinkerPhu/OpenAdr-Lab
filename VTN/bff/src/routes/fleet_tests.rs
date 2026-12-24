//! The fleet routes driven through the router (R-149): the status codes and JSON shapes around
//! the pure rules `fleet_command` already tests.

use std::collections::BTreeMap;
use std::sync::Arc;

use axum::http::{Method, StatusCode};
use lab_core::fleet_channel::{leaf, ven_topic};
use serde_json::json;

use crate::fleet::{apply_message, VenLiveState};
use crate::test_support::{heard_at, send, RecordedCommands};
use crate::AppCtx;

/// ven-1 and ven-2 accept `min_cost` and `opportunistic`; ven-3 has sent telemetry only, so what
/// it accepts is unknown.
fn fleet() -> BTreeMap<String, VenLiveState> {
    let mut fleet = BTreeMap::new();
    let objective = br#"{"objective":"min_cost","source":"profile","set_at":null,
        "profile_objective":"min_cost","available_objectives":["min_cost","opportunistic"]}"#;
    for ven in ["ven-1", "ven-2"] {
        apply_message(&mut fleet, ven, leaf::OBJECTIVE, objective, heard_at());
    }
    apply_message(
        &mut fleet,
        "ven-1",
        leaf::TELEMETRY,
        br#"{"grid":{"net_power_kw":1.5}}"#,
        heard_at(),
    );
    apply_message(&mut fleet, "ven-3", leaf::TELEMETRY, b"{}", heard_at());
    fleet
}

async fn ctx_with_broker() -> (AppCtx, Arc<RecordedCommands>) {
    let recorded = Arc::new(RecordedCommands::default());
    let ctx = AppCtx::for_test()
        .with_commands(recorded.clone())
        .with_fleet(fleet())
        .await;
    (ctx, recorded)
}

#[tokio::test]
async fn an_objective_command_without_a_fleet_broker_is_503() {
    let ctx = AppCtx::for_test().with_fleet(fleet()).await;
    let (status, body) = send(
        ctx,
        Method::PUT,
        "/api/fleet/vens/ven-1/objective",
        Some(json!({"objective": "opportunistic"})),
    )
    .await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(body["error"], "no fleet broker is configured");
}

#[tokio::test]
async fn an_accepted_objective_is_published_retained_on_the_ven_command_leaf() {
    let (ctx, recorded) = ctx_with_broker().await;
    let (status, body) = send(
        ctx,
        Method::PUT,
        "/api/fleet/vens/ven-1/objective",
        Some(json!({"objective": "opportunistic"})),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        body,
        json!({"venName": "ven-1", "objective": "opportunistic"})
    );
    let published = recorded.published();
    assert_eq!(published.len(), 1);
    assert_eq!(
        published[0].0,
        ven_topic("openadr-lab", "ven-1", leaf::COMMAND_OBJECTIVE)
    );
    let payload: serde_json::Value = serde_json::from_slice(&published[0].1).unwrap();
    assert_eq!(payload["objective"], "opportunistic");
}

#[tokio::test]
async fn a_release_publishes_an_empty_retained_message() {
    let (ctx, recorded) = ctx_with_broker().await;
    let (status, _) = send(
        ctx,
        Method::PUT,
        "/api/fleet/vens/ven-1/objective",
        Some(json!({"objective": null})),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(recorded.published()[0].1, Vec::<u8>::new());
}

/// Each refusal has its own status, and nothing is published for any of them.
#[tokio::test]
async fn refused_commands_answer_404_409_or_400_and_publish_nothing() {
    for (ven, objective, expected) in [
        ("ven-9", "opportunistic", StatusCode::NOT_FOUND),
        ("ven-3", "opportunistic", StatusCode::CONFLICT),
        ("ven-1", "max_comfort", StatusCode::BAD_REQUEST),
    ] {
        let (ctx, recorded) = ctx_with_broker().await;
        let (status, body) = send(
            ctx,
            Method::PUT,
            &format!("/api/fleet/vens/{ven}/objective"),
            Some(json!({"objective": objective})),
        )
        .await;
        assert_eq!(status, expected, "{ven} {objective}: {body}");
        assert!(body["error"].as_str().unwrap().contains(ven));
        assert!(recorded.published().is_empty());
    }
}

#[tokio::test]
async fn a_body_that_is_not_an_objective_is_refused_by_the_extractor() {
    let (ctx, recorded) = ctx_with_broker().await;
    let (status, _) = send(
        ctx,
        Method::PUT,
        "/api/fleet/vens/ven-1/objective",
        Some(json!({"objective": 5})),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(recorded.published().is_empty());
}

/// A fleet switch is accepted at once and names the VENs it goes to and the ones it skips; the
/// publishes themselves are spaced on a task of their own (`fleet_command::command_fleet`).
#[tokio::test]
async fn a_fleet_switch_is_accepted_and_names_the_vens_it_skips() {
    let (ctx, _) = ctx_with_broker().await;
    let (status, body) = send(
        ctx,
        Method::PUT,
        "/api/fleet/objective",
        Some(json!({"objective": "opportunistic"})),
    )
    .await;
    assert_eq!(status, StatusCode::ACCEPTED);
    assert_eq!(body["vens"], json!(["ven-1", "ven-2"]));
    assert_eq!(body["skipped"], json!(["ven-3"]));
    assert_eq!(body["spacingSeconds"], 0);
}

/// A group switch goes only to the listed VENs, spaced like a fleet switch.
#[tokio::test]
async fn a_group_switch_goes_only_to_the_listed_vens() {
    let (ctx, _) = ctx_with_broker().await;
    let (status, body) = send(
        ctx,
        Method::PUT,
        "/api/fleet/objective",
        Some(json!({"objective": "opportunistic", "vens": ["ven-2"]})),
    )
    .await;
    assert_eq!(status, StatusCode::ACCEPTED);
    assert_eq!(body["vens"], json!(["ven-2"]));
    assert_eq!(body["skipped"], json!([]));
}

/// A VEN that has said nothing about its power is listed with a null, not a zero, and the fleet
/// sum says how many VENs it is over.
#[tokio::test]
async fn live_fleet_power_lists_a_silent_ven_as_null_not_zero() {
    let ctx = AppCtx::for_test().with_fleet(fleet()).await;
    let (status, body) = send(ctx, Method::GET, "/api/fleet/power", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["source"], "live");
    let ven3 = body["vens"]
        .as_array()
        .unwrap()
        .iter()
        .find(|v| v["venName"] == "ven-3")
        .unwrap();
    assert!(ven3["netPowerKw"].is_null());
    assert_eq!(body["fleet"]["knownVens"], 3);
    assert_eq!(body["fleet"]["contributingVens"], 1);
    assert_eq!(body["fleet"]["netPowerKw"], 1.5);
}

#[tokio::test]
async fn a_ven_plan_without_the_plan_store_is_503() {
    let (status, body) = send(
        AppCtx::for_test(),
        Method::GET,
        "/api/fleet/vens/ven-1/plan",
        None,
    )
    .await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(body["error"], "the plan store is not connected");
}

#[test]
fn ven_list_reads_a_comma_separated_query_and_absent_as_every_ven() {
    use crate::routes::fleet::ven_list;
    assert_eq!(
        ven_list(Some("ven-4, ven-5,,ven-6")),
        vec!["ven-4", "ven-5", "ven-6"]
    );
    assert!(ven_list(Some("")).is_empty());
    assert!(ven_list(None).is_empty());
}

#[tokio::test]
async fn a_plan_with_replan_progress_needs_the_store() {
    let ctx = AppCtx::for_test().with_fleet(fleet()).await;
    let (status, _) = send(
        ctx,
        Method::GET,
        "/api/fleet/plan?since=2026-12-24T10:00:00Z&eventID=ev-1&vens=ven-1",
        None,
    )
    .await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
}
