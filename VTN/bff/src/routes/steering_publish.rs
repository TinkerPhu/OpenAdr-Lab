//! The Steering editor's publish: one daily pattern goes out and the active events of the same kind
//! for the chosen VENs come off (`steering_publish::replaced_events` decides which). And what the
//! editor keeps between visits: drafts saved by name and the last published patterns
//! (`steering_library`). The routes read the VTN, the clock and the VEN targets once and do what
//! the decision says.

use axum::{
    extract::{Query, State},
    http::StatusCode,
    Json,
};
use chrono::Utc;
use serde::Deserialize;
use serde_json::{json, Value};

use crate::routes::fleet::ven_list;
use crate::routes::steering::{failed, store, RouteError};
use crate::steering_library::{self, NewPublished};
use crate::steering_publish::{replaced_events, ReplacedEvent};
use crate::AppCtx;

/// The signal kinds the editor edits; a kind names the editor's tab.
const KINDS: [&str; 2] = ["tariff", "limit"];

fn kind_of(kind: &str) -> Result<&str, RouteError> {
    KINDS
        .contains(&kind)
        .then_some(kind)
        .ok_or_else(|| bad_request(format!("`kind` must be one of {KINDS:?}")))
}

fn bad_request(message: impl Into<String>) -> RouteError {
    (
        StatusCode::BAD_REQUEST,
        Json(json!({ "error": message.into() })),
    )
}

/// The events a publish of `types` to `chosen` would remove, as of now.
async fn replaced_now(
    ctx: &AppCtx,
    types: &[String],
    chosen: &[String],
) -> Result<Vec<ReplacedEvent>, RouteError> {
    let raw = ctx
        .business
        .get_all_pages("/events", None)
        .await
        .map_err(|e| failed("listing the events", e))?;
    // An event this BFF cannot read cannot be judged, so it is left alone (and logged).
    let events: Vec<_> = raw
        .into_iter()
        .filter_map(|row| {
            serde_json::from_value(row)
                .map_err(|e| tracing::warn!(error = %e, "publish: unreadable event left in place"))
                .ok()
        })
        .collect();
    let map = crate::ven_targets::read(ctx).await;
    let mut known: Vec<String> = ctx.fleet.read().await.keys().cloned().collect();
    known.extend(
        map.keys()
            .filter(|v| !known.contains(v))
            .cloned()
            .collect::<Vec<_>>(),
    );
    Ok(replaced_events(
        &events,
        types,
        chosen,
        &known,
        &map,
        Utc::now(),
    ))
}

#[derive(Debug, Deserialize)]
pub struct ReplacedQuery {
    /// The payload types of the kind, comma-separated (`PRICE,EXPORT_PRICE`).
    pub types: String,
    /// The chosen VENs, comma-separated; absent is the whole fleet.
    pub vens: Option<String>,
}

/// `GET /api/steering/replaced?types=&vens=`: what a publish would remove, for the dialog to say so.
pub async fn get_replaced(
    State(ctx): State<AppCtx>,
    Query(q): Query<ReplacedQuery>,
) -> Result<Json<Value>, RouteError> {
    let types = ven_list(Some(&q.types));
    if types.is_empty() {
        return Err(bad_request("`types` names no payload type"));
    }
    let replaced = replaced_now(&ctx, &types, &ven_list(q.vens.as_deref())).await?;
    Ok(Json(json!({ "replaced": replaced })))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PublishRequest {
    /// The event as `/api/events` takes it.
    pub event: Value,
    /// The kind's payload types; the event must carry only these.
    pub payload_types: Vec<String>,
    /// The chosen VENs; empty is the whole fleet.
    #[serde(default)]
    pub vens: Vec<String>,
    /// The editor's tab (`tariff`, `limit`), under which the publish is recorded.
    pub kind: String,
    /// Whom it reaches, in the page's words, for the published list.
    pub audience: String,
    /// The editor's draft, recorded so a click on the published tile loads it again.
    pub draft: Value,
}

/// `POST /api/steering/publish`: creates the event, then removes the active events of the same kind
/// that reach only the chosen VENs. Created first, so the VENs are never without a signal between
/// the two. An event that could not be removed is named in `notRemoved`, never dropped silently.
pub async fn post_publish(
    State(ctx): State<AppCtx>,
    Json(req): Json<PublishRequest>,
) -> Result<Json<Value>, RouteError> {
    let kind = kind_of(&req.kind)?.to_string();
    let draft = crate::signal_workbench::draft_event(&req.event).map_err(bad_request)?;
    let carried = crate::fleet_signals::event_payload_types(&draft);
    if carried.is_empty() || carried.iter().any(|t| !req.payload_types.contains(t)) {
        return Err(bad_request(format!(
            "the event carries {carried:?}, not only {:?}",
            req.payload_types
        )));
    }
    let replaced = replaced_now(&ctx, &req.payload_types, &req.vens).await?;
    let created = ctx
        .business
        .post_json("/events", req.event, None)
        .await
        .map_err(|e| failed("creating the event", e))?;
    let created_id = created
        .get("id")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    let event_name = created.get("eventName").and_then(Value::as_str);
    let recorded = match store(&ctx).await {
        Ok(pool) => {
            let entry = NewPublished {
                kind: &kind,
                event_id: &created_id,
                event_name,
                audience: &req.audience,
                vens: &req.vens,
                draft: &req.draft,
            };
            steering_library::record_published(&pool, &entry, Utc::now())
                .await
                .map_err(
                    |e| tracing::warn!(error = %e, "publish: not recorded in the published list"),
                )
                .is_ok()
        }
        Err(_) => false,
    };
    let mut removed = Vec::new();
    let mut not_removed = Vec::new();
    for ev in replaced.into_iter().filter(|e| e.event_id != created_id) {
        match ctx
            .business
            .delete_json(&format!("/events/{}", ev.event_id), None)
            .await
        {
            Ok(()) => removed.push(ev),
            Err(e) => {
                tracing::warn!(error = %e, event = %ev.event_id, "publish: could not remove a replaced event");
                not_removed.push(ev);
            }
        }
    }
    crate::routes::events::invalidate_events_cache(&ctx).await;
    Ok(Json(json!({
        "event": created,
        "removed": removed,
        "notRemoved": not_removed,
        "recorded": recorded,
    })))
}

#[derive(Debug, Deserialize)]
pub struct KindQuery {
    pub kind: String,
    /// For a delete: the draft's name.
    pub name: Option<String>,
}

/// `GET /api/steering/drafts?kind=`: the saved drafts, most recently saved first.
pub async fn get_drafts(
    State(ctx): State<AppCtx>,
    Query(q): Query<KindQuery>,
) -> Result<Json<Value>, RouteError> {
    let kind = kind_of(&q.kind)?;
    let pool = store(&ctx).await?;
    let drafts = steering_library::drafts(&pool, kind)
        .await
        .map_err(|e| failed("reading the drafts", e))?;
    Ok(Json(json!({ "drafts": drafts })))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveDraftRequest {
    pub kind: String,
    pub name: String,
    pub draft: Value,
    /// The published entry the draft was loaded from, unedited: its tile takes the name.
    pub published_id: Option<i64>,
}

/// `PUT /api/steering/drafts`: saves the draft under its name, replacing one of that name. With
/// `publishedId` (the draft is a published pattern loaded from its tile, unedited) that tile is
/// named too, so it stays in the Published card under the name it was saved as.
pub async fn put_draft(
    State(ctx): State<AppCtx>,
    Json(req): Json<SaveDraftRequest>,
) -> Result<Json<Value>, RouteError> {
    let kind = kind_of(&req.kind)?;
    let name = req.name.trim();
    if name.is_empty() {
        return Err(bad_request("a draft needs a name"));
    }
    let pool = store(&ctx).await?;
    steering_library::save_draft(&pool, kind, name, &req.draft, Utc::now())
        .await
        .map_err(|e| failed("saving the draft", e))?;
    if let Some(id) = req.published_id {
        steering_library::name_published(&pool, kind, id, name)
            .await
            .map_err(|e| failed("naming the published pattern", e))?;
    }
    Ok(Json(json!({ "saved": name })))
}

/// `DELETE /api/steering/drafts?kind=&name=`.
pub async fn delete_draft(
    State(ctx): State<AppCtx>,
    Query(q): Query<KindQuery>,
) -> Result<Json<Value>, RouteError> {
    let kind = kind_of(&q.kind)?;
    let name = q
        .name
        .as_deref()
        .ok_or_else(|| bad_request("`name` is required"))?;
    let pool = store(&ctx).await?;
    let deleted = steering_library::delete_draft(&pool, kind, name)
        .await
        .map_err(|e| failed("deleting the draft", e))?;
    if !deleted {
        return Err((
            StatusCode::NOT_FOUND,
            Json(json!({ "error": "no such draft" })),
        ));
    }
    Ok(Json(json!({ "deleted": name })))
}

/// `GET /api/steering/published?kind=`: the last published patterns, newest first, each with the
/// lowest peak import the fleet planned with it (`published_peak`, brought up to date here).
pub async fn get_published(
    State(ctx): State<AppCtx>,
    Query(q): Query<KindQuery>,
) -> Result<Json<Value>, RouteError> {
    let kind = kind_of(&q.kind)?;
    let pool = store(&ctx).await?;
    let mut published = steering_library::published(&pool, kind)
        .await
        .map_err(|e| failed("reading the published list", e))?;
    let known: Vec<String> = ctx.fleet.read().await.keys().cloned().collect();
    crate::published_peak::bring_up_to_date(&pool, &mut published, &known, Utc::now())
        .await
        .map_err(|e| failed("reading the plans made with the published patterns", e))?;
    Ok(Json(json!({ "published": published })))
}

#[cfg(test)]
mod tests {
    use axum::http::{Method, StatusCode};
    use serde_json::json;

    use crate::test_support::send;
    use crate::AppCtx;

    #[tokio::test]
    async fn post_publish_refuses_an_event_of_another_kind() {
        let body = json!({
            "event": {
                "programID": "p",
                "intervalPeriod": { "start": "2026-12-31T14:00:00Z" },
                "intervals": [{ "id": 0, "intervalPeriod": { "start": "2026-12-31T14:00:00Z", "duration": "PT1H" },
                                "payloads": [{ "type": "IMPORT_CAPACITY_LIMIT", "values": [5.0] }] }],
            },
            "payloadTypes": ["PRICE", "EXPORT_PRICE"],
            "kind": "tariff",
            "audience": "Whole fleet",
            "draft": {},
        });
        let (status, _) = send(
            AppCtx::for_test(),
            Method::POST,
            "/api/steering/publish",
            Some(body),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn the_library_routes_check_the_kind_and_need_the_store() {
        let ctx = AppCtx::for_test;
        for (method, uri, body) in [
            (Method::GET, "/api/steering/drafts?kind=tariff", None),
            (Method::GET, "/api/steering/published?kind=limit", None),
            (
                Method::DELETE,
                "/api/steering/drafts?kind=tariff&name=a",
                None,
            ),
            (
                Method::PUT,
                "/api/steering/drafts",
                Some(json!({"kind": "tariff", "name": "a", "draft": {}})),
            ),
        ] {
            let (status, _) = send(ctx(), method, uri, body).await;
            assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{uri}");
        }
        let (status, _) = send(ctx(), Method::GET, "/api/steering/drafts?kind=price", None).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        let body = json!({"kind": "tariff", "name": " ", "draft": {}});
        let (status, _) = send(ctx(), Method::PUT, "/api/steering/drafts", Some(body)).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn get_replaced_needs_the_kind_and_the_vtn() {
        let ctx = AppCtx::for_test;
        let (status, _) = send(ctx(), Method::GET, "/api/steering/replaced?types=", None).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        let (status, _) = send(
            ctx(),
            Method::GET,
            "/api/steering/replaced?types=PRICE",
            None,
        )
        .await;
        assert_eq!(status, StatusCode::BAD_GATEWAY);
    }
}
