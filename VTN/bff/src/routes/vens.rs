use axum::{
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    Json,
};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::error::AppError;
use crate::routes::request_id;
use crate::AppCtx;

pub async fn get_vens(
    State(ctx): State<AppCtx>,
    headers: HeaderMap,
) -> Result<Json<serde_json::Value>, AppError> {
    let rid = request_id(&headers);
    let data = crate::routes::cached_collection(
        &ctx.business,
        &ctx,
        "vens",
        "/vens",
        ctx.config.cache_ttl_vens,
        rid.as_deref(),
    )
    .await?;
    Ok(Json(data))
}

pub async fn delete_ven(
    State(ctx): State<AppCtx>,
    Path(id): Path<String>,
    headers: HeaderMap,
) -> Result<Json<serde_json::Value>, AppError> {
    let rid = request_id(&headers);
    ctx.business
        .delete_json(&format!("/vens/{id}"), rid.as_deref())
        .await?;
    ctx.cache.invalidate("vens").await;
    Ok(Json(serde_json::json!({"deleted": id})))
}

#[derive(Deserialize)]
pub struct VenTagsBody {
    pub tags: Vec<String>,
}

type TagsError = (StatusCode, Json<Value>);

/// `PUT /api/vens/:id/tags` — replace a VEN's tags, the groups the operator names it into
/// (`ven_targets`). The VEN object keeps its own name as its first target, its client and its
/// attributes; only the further targets change. An event targeted at a tag then reaches the VEN
/// at its next poll, through the VTN's own target matching.
pub async fn put_ven_tags(
    State(ctx): State<AppCtx>,
    Path(id): Path<String>,
    headers: HeaderMap,
    Json(body): Json<VenTagsBody>,
) -> Result<Json<Value>, TagsError> {
    let rid = request_id(&headers);
    let upstream = |what: &str, e: anyhow::Error| {
        tracing::warn!(error = %e, "VEN tags: {what}");
        (
            StatusCode::BAD_GATEWAY,
            Json(json!({ "error": format!("{what} failed at the VTN") })),
        )
    };
    let ven = ctx
        .business
        .get_json(&format!("/vens/{id}"), rid.as_deref())
        .await
        .map_err(|e| upstream("reading the VEN", e))?;
    let vens = ctx
        .business
        .get_all_pages("/vens", rid.as_deref())
        .await
        .map_err(|e| upstream("listing the VENs", e))?;
    let names: Vec<String> = crate::ven_targets::from_vens(&vens).into_keys().collect();
    let name = ven
        .get("venName")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let targets = crate::ven_targets::targets_for_tags(name, &body.tags, &names)
        .map_err(|e| (StatusCode::BAD_REQUEST, Json(json!({ "error": e }))))?;
    let saved = ctx
        .business
        .put_json(
            &format!("/vens/{id}"),
            tagged_ven_body(&ven, &targets),
            rid.as_deref(),
        )
        .await
        .map_err(|e| upstream("saving the VEN", e))?;
    ctx.cache.invalidate("vens").await;
    Ok(Json(saved))
}

/// The `PUT /vens/{id}` body that gives a VEN object `targets`: the object as the VTN returned
/// it, without the fields the VTN assigns, with the request discriminator a PUT needs (a GET
/// carries none). `clientID` stays: it is part of the 3.1 body.
fn tagged_ven_body(ven: &Value, targets: &[String]) -> Value {
    let mut body = ven.as_object().cloned().unwrap_or_default();
    for assigned in ["id", "createdDateTime", "modificationDateTime"] {
        body.remove(assigned);
    }
    body.insert("objectType".into(), json!("BL_VEN_REQUEST"));
    body.insert("targets".into(), json!(targets));
    Value::Object(body)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tagged_ven_body_keeps_client_and_attributes_and_drops_what_the_vtn_assigns() {
        let ven = json!({
            "id": "abc", "createdDateTime": "x", "modificationDateTime": "y",
            "clientID": "ven-2", "venName": "ven-2", "targets": ["ven-2"],
            "attributes": [{"type": "PERSONA", "values": ["family"]}]
        });
        let body = tagged_ven_body(&ven, &["ven-2".into(), "feeder-east".into()]);
        assert_eq!(
            body,
            json!({
                "objectType": "BL_VEN_REQUEST", "clientID": "ven-2", "venName": "ven-2",
                "targets": ["ven-2", "feeder-east"],
                "attributes": [{"type": "PERSONA", "values": ["family"]}]
            })
        );
    }
}
