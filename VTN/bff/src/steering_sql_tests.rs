//! The BFF's tables against a real Postgres: the plan-accuracy refresh and the "seen since" query;
//! the Steering editor's saved drafts and published list;
//! and the recorder's report lookup and retention and the power history's rollup-plus-raw read,
//! which keep those pages fast.
//!
//! Ignored by default (the BFF's unit tests have no database). Run against a throwaway database
//! named `steering_test`, which the test empties first and refuses to touch under any other name:
//! `STEERING_TEST_DATABASE_URL=postgres://user:pw@host:port/steering_test \
//!  cargo test -- --ignored steering_sql`.

use chrono::{DateTime, Duration, Utc};
use serde_json::json;
use sqlx::PgPool;

fn h(n: i64) -> DateTime<Utc> {
    DateTime::from_timestamp(1_766_570_400 + n * 3600, 0).unwrap()
}

async fn throwaway() -> PgPool {
    let url = std::env::var("STEERING_TEST_DATABASE_URL").expect("STEERING_TEST_DATABASE_URL");
    let pool = PgPool::connect(&url).await.unwrap();
    let db: String = sqlx::query_scalar("SELECT current_database()")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(
        db, "steering_test",
        "refusing to empty a database not named steering_test"
    );
    sqlx::query("DROP SCHEMA IF EXISTS lab_recorder CASCADE")
        .execute(&pool)
        .await
        .unwrap();
    crate::fleet_store::init_schema(&pool).await.unwrap();
    crate::recorder::init_schema(&pool).await.unwrap();
    pool
}

async fn accuracy_compares_each_lead_s_plan_with_the_hour_measured(pool: &PgPool) {
    // ven-2 adopted one plan 30 h before hour 1, planning 6 kW net for it; it drew 4 kW.
    let plan = json!({
        "id": "p-1",
        "created_at": (h(1) - Duration::hours(30)).to_rfc3339(),
        "slots": [{"start": h(1).to_rfc3339(), "end": h(2).to_rfc3339(),
                   "net_import_kw": 7.0, "net_export_kw": 1.0}]
    });
    let row = crate::fleet_plan::PlanRow::from_message("ven-2", &plan, h(0)).unwrap();
    crate::fleet_plan::insert_plan_batch(pool, &[row])
        .await
        .unwrap();
    for m in 0..60 {
        sqlx::query(
            "INSERT INTO lab_recorder.fleet_telemetry_1m (ven_name, bucket, net_power_kw_mean, samples)
             VALUES ('ven-2', $1, 4.0, 12)",
        )
        .bind(h(1) + Duration::minutes(m))
        .execute(pool)
        .await
        .unwrap();
    }
    let written = crate::plan_accuracy::refresh(pool, h(2) + Duration::minutes(10))
        .await
        .unwrap();
    assert_eq!(
        written, 4,
        "one row per lead band for the one finished hour with a plan"
    );
    let rows = crate::plan_accuracy::load(pool).await.unwrap();
    let one = rows
        .iter()
        .find(|r| r.hour == h(1) && r.lead_hours == 24)
        .unwrap();
    assert_eq!((one.planned_kw, one.measured_kw), (6.0, 4.0));
    assert_eq!(
        crate::plan_accuracy::refresh(pool, h(2) + Duration::minutes(10))
            .await
            .unwrap(),
        0,
        "nothing new to store"
    );
}

async fn seen_since_takes_each_ven_s_first_arrival_after_the_change(pool: &PgPool) {
    for (ven, minute) in [("ven-4", -5), ("ven-4", 2), ("ven-4", 9), ("ven-5", 3)] {
        sqlx::query(
            "INSERT INTO lab_recorder.fleet_trace (ven_name, ts, received_at, kind, event_id, payload_json)
             VALUES ($1, $2, $2, 'OpenAdrArrived', 'ev-steer', '{}')",
        )
        .bind(ven)
        .bind(h(0) + Duration::minutes(minute))
        .execute(pool)
        .await
        .unwrap();
    }
    let seen = crate::replan_progress::seen_since(pool, "ev-steer", h(0))
        .await
        .unwrap();
    assert_eq!(seen.get("ven-4"), Some(&(h(0) + Duration::minutes(2))));
    assert_eq!(seen.get("ven-5"), Some(&(h(0) + Duration::minutes(3))));
}

async fn store_report(
    pool: &PgPool,
    id: &str,
    modified: &str,
    received: DateTime<Utc>,
    end_h: i64,
) {
    sqlx::query(
        "INSERT INTO lab_recorder.reports_received
            (report_id, modification_date_time, received_at, payload_json, max_interval_end)
         VALUES ($1, $2, $3, '{}', $4)",
    )
    .bind(id)
    .bind(modified)
    .bind(received)
    .bind(h(end_h))
    .execute(pool)
    .await
    .unwrap();
}

async fn latest_versions_reads_each_report_s_newest_and_retention_drops_the_old(pool: &PgPool) {
    store_report(pool, "rep-a", "v1", h(0), 1).await;
    store_report(pool, "rep-a", "v2", h(1), 2).await;
    store_report(pool, "rep-b", "v1", h(0) - Duration::days(40), 5).await;
    let ids = ["rep-a", "rep-b", "rep-never"].map(String::from);
    let latest = crate::recorder::latest_versions(pool, &ids).await.unwrap();
    assert_eq!(latest.get("rep-a"), Some(&("v2".to_string(), Some(h(2)))));
    assert_eq!(latest.get("rep-b"), Some(&("v1".to_string(), Some(h(5)))));
    assert!(!latest.contains_key("rep-never"));

    assert_eq!(crate::recorder::run_retention(pool, h(2)).await.unwrap(), 1);
    let latest = crate::recorder::latest_versions(pool, &ids).await.unwrap();
    assert!(!latest.contains_key("rep-b"));
    assert_eq!(latest.len(), 1);
}

async fn power_series_reads_the_rollup_and_the_raw_minutes_after_it(pool: &PgPool) {
    // Rolled up to 00:02 (that bucket incomplete); raw samples go on to 00:03.
    for (minute, kw) in [(0, 1.0), (1, 2.0), (2, 99.0)] {
        sqlx::query(
            "INSERT INTO lab_recorder.fleet_telemetry_1m (ven_name, bucket, net_power_kw_mean, samples)
             VALUES ('ven-1', $1, $2, 12)",
        )
        .bind(h(10) + Duration::minutes(minute))
        .bind(kw)
        .execute(pool)
        .await
        .unwrap();
    }
    for (minute, kw) in [(2, 3.0), (3, 4.0)] {
        sqlx::query(
            "INSERT INTO lab_recorder.fleet_telemetry (ven_name, ts, received_at, net_power_kw, payload_json)
             VALUES ('ven-1', $1, $1, $2, '{}')",
        )
        .bind(h(10) + Duration::minutes(minute))
        .bind(kw)
        .execute(pool)
        .await
        .unwrap();
    }
    let (source, series) = crate::fleet_history::power_series(
        pool,
        h(10),
        h(10) + Duration::minutes(4),
        Duration::minutes(1),
        h(10) + Duration::minutes(4),
    )
    .await
    .unwrap();
    assert_eq!(source, "rollup");
    let values: Vec<f64> = series[0].1.samples.iter().map(|(_, v)| *v).collect();
    assert_eq!(values, vec![1.0, 2.0, 3.0, 4.0]);
}

async fn the_library_keeps_drafts_by_name_and_the_last_ten_published(pool: &PgPool) {
    use crate::steering_library::{self as lib, NewPublished, PUBLISHED_KEPT};
    lib::save_draft(pool, "tariff", "cheap noon", &json!({"v": 1}), h(0))
        .await
        .unwrap();
    lib::save_draft(pool, "tariff", "cheap noon", &json!({"v": 2}), h(1))
        .await
        .unwrap();
    lib::save_draft(pool, "limit", "cap", &json!({"v": 3}), h(2))
        .await
        .unwrap();
    let drafts = lib::drafts(pool, "tariff").await.unwrap();
    assert_eq!(drafts.len(), 1, "one draft per name and kind");
    assert_eq!(drafts[0].draft, json!({"v": 2}));
    assert!(lib::delete_draft(pool, "tariff", "cheap noon")
        .await
        .unwrap());
    assert!(!lib::delete_draft(pool, "tariff", "cheap noon")
        .await
        .unwrap());

    for n in 0..12 {
        let id = format!("e{n}");
        let entry = NewPublished {
            kind: "tariff",
            event_id: &id,
            event_name: Some("tariff"),
            audience: "Whole fleet",
            vens: &[],
            draft: &json!({"n": n}),
        };
        lib::record_published(pool, &entry, h(n)).await.unwrap();
    }
    let published = lib::published(pool, "tariff").await.unwrap();
    assert_eq!(published.len() as i64, PUBLISHED_KEPT);
    assert_eq!(published[0].event_id, "e11", "newest first");
    assert_eq!(
        published.last().unwrap().event_id,
        "e2",
        "the oldest two are gone"
    );
    assert!(lib::published(pool, "limit").await.unwrap().is_empty());

    // Save as on a tile names it; the peak is stored with the instant it is complete up to.
    let newest = &published[0];
    assert_eq!(
        (newest.saved_name.clone(), newest.peak_through),
        (None, None)
    );
    assert!(lib::name_published(pool, "tariff", newest.id, "balance 01")
        .await
        .unwrap());
    assert!(
        !lib::name_published(pool, "limit", newest.id, "x")
            .await
            .unwrap(),
        "another kind's entry"
    );
    lib::record_peak(pool, newest.id, Some(38.5), h(20))
        .await
        .unwrap();
    let again = lib::published(pool, "tariff").await.unwrap();
    assert_eq!(again[0].saved_name.as_deref(), Some("balance 01"));
    assert_eq!(
        (again[0].lowest_peak_import_kw, again[0].peak_through),
        (Some(38.5), Some(h(20)))
    );
}

async fn plans_adopted_between_replays_a_window_in_adoption_order(pool: &PgPool) {
    let plan = |id: &str, at: DateTime<Utc>| {
        json!({"id": id, "created_at": at.to_rfc3339(),
               "slots": [{"start": at.to_rfc3339(), "end": (at + Duration::hours(1)).to_rfc3339(),
                          "net_import_kw": 3.0, "net_export_kw": 0.0}]})
    };
    let rows: Vec<_> = [
        ("ven-7", "w1", h(100)),
        ("ven-8", "w2", h(102)),
        ("ven-7", "w3", h(101)),
    ]
    .iter()
    .map(|(ven, id, at)| {
        crate::fleet_plan::PlanRow::from_message(ven, &plan(id, *at), *at).unwrap()
    })
    .collect();
    crate::fleet_plan::insert_plan_batch(pool, &rows)
        .await
        .unwrap();
    let got = crate::fleet_plan::plans_adopted_between(pool, h(100), h(102))
        .await
        .unwrap();
    let ids: Vec<&str> = got.iter().map(|p| p.plan_id.as_str()).collect();
    assert_eq!(
        ids,
        ["w3", "w2"],
        "after `from`, up to and with `to`, oldest first"
    );
}

async fn published_up_to_date_stores_how_far_each_entry_read(pool: &PgPool) {
    // After the library test: tariff e11 (published at h(11)) is complete up to h(20), e10 ended
    // when e11 was published. A pass at h(30) reads on to h(30) for the open one and closes e10.
    let got = crate::published_peak::published_up_to_date(pool, "tariff", &[], h(30))
        .await
        .unwrap();
    assert_eq!(
        (got[0].event_id.as_str(), got[0].peak_through),
        ("e11", Some(h(30)))
    );
    assert_eq!(
        got[1].peak_through,
        Some(h(11)),
        "e10 closes at e11's publish"
    );
    let stored = crate::steering_library::published(pool, "tariff")
        .await
        .unwrap();
    assert_eq!(
        stored[0].peak_through,
        Some(h(30)),
        "stored, so the next visit starts there"
    );
    let index: Option<String> = sqlx::query_scalar(
        "SELECT indexdef FROM pg_indexes WHERE indexname = 'fleet_plan_created_idx'",
    )
    .fetch_optional(pool)
    .await
    .unwrap();
    assert!(
        index.is_some_and(|d| d.ends_with("(created_at)")),
        "the window read has its index"
    );
}

#[tokio::test]
#[ignore = "needs STEERING_TEST_DATABASE_URL: a throwaway Postgres database named steering_test"]
async fn steering_sql_round_trips() {
    let pool = throwaway().await;
    accuracy_compares_each_lead_s_plan_with_the_hour_measured(&pool).await;
    seen_since_takes_each_ven_s_first_arrival_after_the_change(&pool).await;
    latest_versions_reads_each_report_s_newest_and_retention_drops_the_old(&pool).await;
    power_series_reads_the_rollup_and_the_raw_minutes_after_it(&pool).await;
    the_library_keeps_drafts_by_name_and_the_last_ten_published(&pool).await;
    plans_adopted_between_replays_a_window_in_adoption_order(&pool).await;
    published_up_to_date_stores_how_far_each_entry_read(&pool).await;
}
