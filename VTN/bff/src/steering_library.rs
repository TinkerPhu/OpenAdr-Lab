//! What the Steering editor keeps between visits: drafts saved by name, and the last published
//! patterns, so the operator can return to an earlier experiment with one click.
//!
//! Both are per signal kind (`tariff`, `limit`) and hold the editor's draft as it was, as JSON the
//! UI wrote (`SignalDraft`): this module stores and returns it and reads nothing inside it. The
//! published list holds at most `PUBLISHED_KEPT` per kind; older entries are deleted when a new one
//! is recorded. Whether one is still in force is not stored: the UI reads that from the fleet's
//! signals, which are the only answer to it.

use anyhow::Result;
use chrono::{DateTime, Utc};
use serde::Serialize;
use serde_json::Value;
use sqlx::{PgPool, Row};

/// How many published patterns are kept per kind.
pub const PUBLISHED_KEPT: i64 = 10;

pub async fn init_schema(pool: &PgPool) -> Result<()> {
    sqlx::query(
        "CREATE TABLE IF NOT EXISTS lab_recorder.steering_draft (
            kind TEXT NOT NULL,
            name TEXT NOT NULL,
            saved_at TIMESTAMPTZ NOT NULL,
            draft JSONB NOT NULL,
            PRIMARY KEY (kind, name)
        )",
    )
    .execute(pool)
    .await?;
    sqlx::query(
        "CREATE TABLE IF NOT EXISTS lab_recorder.steering_published (
            id BIGSERIAL PRIMARY KEY,
            kind TEXT NOT NULL,
            event_id TEXT NOT NULL,
            event_name TEXT,
            published_at TIMESTAMPTZ NOT NULL,
            audience TEXT NOT NULL,
            vens JSONB NOT NULL,
            draft JSONB NOT NULL
        )",
    )
    .execute(pool)
    .await?;
    sqlx::query(
        "CREATE INDEX IF NOT EXISTS steering_published_kind_at
         ON lab_recorder.steering_published (kind, published_at DESC)",
    )
    .execute(pool)
    .await?;
    Ok(())
}

/// A draft saved by name.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SavedDraft {
    pub kind: String,
    pub name: String,
    pub saved_at: DateTime<Utc>,
    pub draft: Value,
}

/// One published pattern: the event it became, whom it reached and the draft it was made from.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Published {
    pub id: i64,
    pub kind: String,
    #[serde(rename = "eventID")]
    pub event_id: String,
    pub event_name: Option<String>,
    pub published_at: DateTime<Utc>,
    /// The audience in words, as the page named it ("Whole fleet", "Tag feeder-east").
    pub audience: String,
    /// The VENs chosen; empty is the whole fleet.
    pub vens: Value,
    pub draft: Value,
}

/// Saves `draft` under `name`, replacing a draft of that name.
pub async fn save_draft(
    pool: &PgPool,
    kind: &str,
    name: &str,
    draft: &Value,
    now: DateTime<Utc>,
) -> Result<()> {
    sqlx::query(
        "INSERT INTO lab_recorder.steering_draft (kind, name, saved_at, draft)
         VALUES ($1, $2, $3, $4)
         ON CONFLICT (kind, name) DO UPDATE SET saved_at = EXCLUDED.saved_at, draft = EXCLUDED.draft",
    )
    .bind(kind)
    .bind(name)
    .bind(now)
    .bind(draft)
    .execute(pool)
    .await?;
    Ok(())
}

/// The drafts of `kind`, most recently saved first.
pub async fn drafts(pool: &PgPool, kind: &str) -> Result<Vec<SavedDraft>> {
    let rows = sqlx::query(
        "SELECT kind, name, saved_at, draft FROM lab_recorder.steering_draft
         WHERE kind = $1 ORDER BY saved_at DESC, name",
    )
    .bind(kind)
    .fetch_all(pool)
    .await?;
    Ok(rows
        .into_iter()
        .map(|r| SavedDraft {
            kind: r.get("kind"),
            name: r.get("name"),
            saved_at: r.get("saved_at"),
            draft: r.get("draft"),
        })
        .collect())
}

/// Deletes the draft `name`; false when there was none.
pub async fn delete_draft(pool: &PgPool, kind: &str, name: &str) -> Result<bool> {
    let done = sqlx::query("DELETE FROM lab_recorder.steering_draft WHERE kind = $1 AND name = $2")
        .bind(kind)
        .bind(name)
        .execute(pool)
        .await?;
    Ok(done.rows_affected() > 0)
}

/// What a publish records.
pub struct NewPublished<'a> {
    pub kind: &'a str,
    pub event_id: &'a str,
    pub event_name: Option<&'a str>,
    pub audience: &'a str,
    pub vens: &'a [String],
    pub draft: &'a Value,
}

/// Records a publish and keeps only the newest `PUBLISHED_KEPT` of its kind.
pub async fn record_published(
    pool: &PgPool,
    p: &NewPublished<'_>,
    now: DateTime<Utc>,
) -> Result<()> {
    sqlx::query(
        "INSERT INTO lab_recorder.steering_published
            (kind, event_id, event_name, published_at, audience, vens, draft)
         VALUES ($1, $2, $3, $4, $5, $6, $7)",
    )
    .bind(p.kind)
    .bind(p.event_id)
    .bind(p.event_name)
    .bind(now)
    .bind(p.audience)
    .bind(serde_json::json!(p.vens))
    .bind(p.draft)
    .execute(pool)
    .await?;
    sqlx::query(
        "DELETE FROM lab_recorder.steering_published
         WHERE kind = $1 AND id NOT IN (
            SELECT id FROM lab_recorder.steering_published
            WHERE kind = $1 ORDER BY published_at DESC, id DESC LIMIT $2)",
    )
    .bind(p.kind)
    .bind(PUBLISHED_KEPT)
    .execute(pool)
    .await?;
    Ok(())
}

/// The published patterns of `kind`, newest first, at most `PUBLISHED_KEPT`.
pub async fn published(pool: &PgPool, kind: &str) -> Result<Vec<Published>> {
    let rows = sqlx::query(
        "SELECT id, kind, event_id, event_name, published_at, audience, vens, draft
         FROM lab_recorder.steering_published
         WHERE kind = $1 ORDER BY published_at DESC, id DESC LIMIT $2",
    )
    .bind(kind)
    .bind(PUBLISHED_KEPT)
    .fetch_all(pool)
    .await?;
    Ok(rows
        .into_iter()
        .map(|r| Published {
            id: r.get("id"),
            kind: r.get("kind"),
            event_id: r.get("event_id"),
            event_name: r.get("event_name"),
            published_at: r.get("published_at"),
            audience: r.get("audience"),
            vens: r.get("vens"),
            draft: r.get("draft"),
        })
        .collect())
}
