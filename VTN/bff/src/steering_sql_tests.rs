//! The steering tables against a real Postgres: the versioned target, the runs and the restart
//! rule, the plan-accuracy refresh, and the "seen since" query.
//!
//! Ignored by default (the BFF's unit tests have no database). Run against a throwaway database
//! named `steering_test`, which the test empties first and refuses to touch under any other name:
//! `STEERING_TEST_DATABASE_URL=postgres://user:pw@host:port/steering_test \
//!  cargo test -- --ignored steering_sql`.

use chrono::{DateTime, Duration, Utc};
use serde_json::json;
use sqlx::PgPool;

use crate::steering_advice::AdvisorSettings;
use crate::steering_gap::{Gap, TargetSlot};
use crate::steering_run::{Run, RunState};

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
    pool
}

fn slots(kw: f64) -> Vec<TargetSlot> {
    vec![TargetSlot {
        start: h(1),
        end: h(2),
        target_kw: kw,
    }]
}

async fn target_saves_are_versioned(pool: &PgPool) {
    use crate::steering_target::{load, save};
    assert_eq!(load(pool).await.unwrap().version, 0);
    assert_eq!(
        save(pool, 0, &slots(40.0), h(0))
            .await
            .unwrap()
            .unwrap()
            .version,
        1
    );
    assert!(
        save(pool, 0, &slots(41.0), h(0)).await.unwrap().is_none(),
        "a second first save"
    );
    assert_eq!(
        save(pool, 1, &slots(45.0), h(0))
            .await
            .unwrap()
            .unwrap()
            .version,
        2
    );
    assert!(
        save(pool, 1, &slots(50.0), h(0)).await.unwrap().is_none(),
        "a stale save"
    );
    let stored = load(pool).await.unwrap();
    assert_eq!((stored.version, stored.slots), (2, slots(45.0)));
    assert_eq!(
        save(pool, 2, &[], h(0)).await.unwrap().unwrap().version,
        3,
        "clear keeps counting"
    );
}

async fn runs_are_kept_and_a_waiting_one_is_interrupted_on_restart(pool: &PgPool) {
    use crate::steering_run_store::{latest, mark_interrupted, save};
    let gap = Gap {
        rows: vec![],
        mean_abs_gap_kw: Some(8.0),
        complete_rows: 1,
        steered_vens: 3,
    };
    let mut run = Run {
        id: 0,
        created_at: h(0),
        event_id: "ev-steer".into(),
        vens: vec!["ven-4".into()],
        target: slots(45.0),
        settings: AdvisorSettings::default(),
        threshold_kw: 2.0,
        rounds_asked: 0,
        state: RunState::Suggesting,
        stop_reason: None,
        note: None,
        baseline: gap,
        hours: vec![h(1)],
        gains: vec![0.005],
        suggestion: vec![],
        rounds: vec![],
        frozen: false,
        strategy: crate::steering_run::Strategy::Prices,
        limit_events: vec![],
        limits: vec![],
        limit_suggestion: vec![],
    };
    run.id = save(pool, &run).await.unwrap();
    assert_eq!(latest(pool).await.unwrap().unwrap().id, run.id);
    run.state = RunState::Waiting;
    save(pool, &run).await.unwrap();
    assert_eq!(mark_interrupted(pool).await.unwrap(), 1);
    let after = latest(pool).await.unwrap().unwrap();
    assert_eq!(after.state, RunState::Interrupted);
    assert!(after.note.unwrap().contains("restarted"));
    assert_eq!(
        mark_interrupted(pool).await.unwrap(),
        0,
        "a suggesting or closed run is left"
    );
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

#[tokio::test]
#[ignore = "needs STEERING_TEST_DATABASE_URL: a throwaway Postgres database named steering_test"]
async fn steering_sql_round_trips() {
    let pool = throwaway().await;
    target_saves_are_versioned(&pool).await;
    runs_are_kept_and_a_waiting_one_is_interrupted_on_restart(&pool).await;
    accuracy_compares_each_lead_s_plan_with_the_hour_measured(&pool).await;
    seen_since_takes_each_ven_s_first_arrival_after_the_change(&pool).await;
}
