//! A whole advisor run in virtual time against a fake fleet: one steered hour whose plan answers
//! the price like a real fleet would (−250 kW per EUR/kWh around 52 kW at 0.30 EUR/kWh), a VTN
//! that holds one event, and a store that keeps every save.

use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use chrono::{DateTime, Utc};
use serde_json::{json, Value};

use super::*;
use crate::steering_gap::gap;

const START: &str = "2026-12-24T17:00:00Z";
const END: &str = "2026-12-24T18:00:00Z";

fn t(s: &str) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339(s).unwrap().with_timezone(&Utc)
}

/// One `pin` call: the VENs and the `until` (`None`: a release).
type PinCall = (Vec<String>, Option<DateTime<Utc>>);

struct Fake {
    base: DateTime<Utc>,
    origin: tokio::time::Instant,
    event: Mutex<Value>,
    puts: Mutex<usize>,
    deleted: Mutex<bool>,
    saves: Mutex<Vec<Run>>,
    /// Every pin asked for: the VENs and the `until` (`None`: a release).
    pins: Mutex<Vec<PinCall>>,
    /// How long after an update the VENs have all replanned; `None`: one never does.
    replans_after: Option<chrono::Duration>,
}

impl Fake {
    fn new(replans_after: Option<chrono::Duration>) -> Self {
        Self {
            base: t("2026-12-24T09:00:00Z"),
            origin: tokio::time::Instant::now(),
            event: Mutex::new(json!({
                "id": "ev-steer",
                "createdDateTime": "2026-12-24T08:00:00Z",
                "modificationDateTime": "2026-12-24T08:00:00Z",
                "objectType": "EVENT",
                "programID": "prog-1",
                "eventName": "steering",
                "priority": 2,
                "targets": [],
                "payloadDescriptors": [{"payloadType": "PRICE", "units": "KWH", "currency": "EUR"}],
                "intervalPeriod": {"start": START},
                "intervals": [{"id": 0, "intervalPeriod": {"start": START, "duration": "PT1H"},
                               "payloads": [{"type": "PRICE", "values": [0.30]}]}]
            })),
            puts: Mutex::new(0),
            deleted: Mutex::new(false),
            saves: Mutex::new(vec![]),
            pins: Mutex::new(vec![]),
            replans_after,
        }
    }

    fn price(&self) -> f64 {
        self.event.lock().unwrap()["intervals"][0]["payloads"][0]["values"][0]
            .as_f64()
            .unwrap()
    }

    fn planned_kw(&self) -> f64 {
        52.0 - 250.0 * (self.price() - 0.30)
    }
}

fn target(kw: f64) -> Vec<TargetSlot> {
    vec![TargetSlot {
        start: t(START),
        end: t(END),
        target_kw: kw,
    }]
}

impl SteeringPorts for Fake {
    fn now(&self) -> DateTime<Utc> {
        self.base + chrono::Duration::from_std(self.origin.elapsed()).unwrap()
    }
    async fn sleep(&self, d: std::time::Duration) {
        tokio::time::sleep(d).await
    }
    async fn read_event(&self, _id: &str) -> Result<Value> {
        Ok(self.event.lock().unwrap().clone())
    }
    async fn put_event(&self, _id: &str, body: Value) -> Result<()> {
        let mut e = self.event.lock().unwrap();
        e["intervals"] = body["intervals"].clone();
        *self.puts.lock().unwrap() += 1;
        Ok(())
    }
    async fn delete_event(&self, _id: &str) -> Result<()> {
        *self.deleted.lock().unwrap() = true;
        Ok(())
    }
    async fn reader(&self) -> PayloadReader {
        PayloadReader::default()
    }
    async fn gap(&self, _vens: &[String], target: &[TargetSlot]) -> Result<Gap> {
        // The plan as the steered VENs now intend it: complete over the hour.
        let planned = self.planned_kw();
        let g = gap(
            &crate::fleet_plan::FleetPlan {
                at: self.now(),
                step_seconds: 3600,
                points: vec![crate::fleet_plan::FleetPlanPoint {
                    ts: t(START),
                    net_import_kw: planned,
                    net_export_kw: 0.0,
                    contributing_vens: 3,
                }],
                plans: vec![],
                vens_without_plan: vec![],
            },
            target,
            3,
        );
        Ok(g)
    }
    async fn replan(
        &self,
        _vens: &[String],
        since: DateTime<Utc>,
        _id: &str,
    ) -> Result<ReplanProgress> {
        let settled = self
            .replans_after
            .is_some_and(|after| self.now() - since >= after);
        Ok(ReplanProgress {
            replanned: if settled { 3 } else { 2 },
            total: 3,
            settled,
            pending: if settled {
                vec![]
            } else {
                vec!["ven-6".into()]
            },
            label: format!("{} of 3 VENs replanned", if settled { 3 } else { 2 }),
        })
    }
    async fn save(&self, run: &Run) -> Result<i64> {
        self.saves.lock().unwrap().push(run.clone());
        Ok(7)
    }
    async fn pin(&self, vens: &[String], until: Option<DateTime<Utc>>) -> Result<()> {
        self.pins.lock().unwrap().push((vens.to_vec(), until));
        Ok(())
    }
}

fn request(threshold_kw: f64) -> StartRequest {
    StartRequest {
        event_id: "ev-steer".into(),
        vens: vec![],
        threshold_kw,
        settings: AdvisorSettings::default(),
        freeze: false,
    }
}

#[tokio::test(start_paused = true)]
async fn a_frozen_run_pins_its_vens_before_measuring_and_releases_them_when_it_ends() {
    let fake = Fake::new(Some(chrono::Duration::seconds(30)));
    let req = StartRequest {
        vens: vec!["ven-4".into()],
        freeze: true,
        ..request(1.0)
    };
    let run = start(&fake, req, target(44.0)).await.unwrap();
    assert!(run.frozen);
    assert_eq!(
        *fake.pins.lock().unwrap(),
        vec![(
            vec!["ven-4".to_string()],
            Some(fake.base + chrono::Duration::hours(6))
        )],
        "pinned for at most 6 h before the baseline"
    );
    let mut closed = stopped(run, None);
    save(&fake, &mut closed).await.unwrap();
    assert_eq!(
        fake.pins.lock().unwrap().last(),
        Some(&(vec!["ven-4".to_string()], None)),
        "released when the run closed"
    );
}

#[tokio::test(start_paused = true)]
async fn a_run_without_freeze_never_pins() {
    let fake = Fake::new(Some(chrono::Duration::seconds(30)));
    let run = start(&fake, request(1.0), target(44.0)).await.unwrap();
    let mut closed = stopped(run, None);
    save(&fake, &mut closed).await.unwrap();
    assert!(fake.pins.lock().unwrap().is_empty());
}

#[tokio::test(start_paused = true)]
async fn start_measures_the_gap_and_suggests_without_publishing() {
    let fake = Fake::new(Some(chrono::Duration::seconds(30)));
    let run = start(&fake, request(1.0), target(44.0)).await.unwrap();
    assert_eq!(run.id, 7);
    assert_eq!(run.state, RunState::Suggesting);
    assert_eq!(run.baseline.mean_abs_gap_kw, Some(8.0));
    assert_eq!(run.suggestion[0].to.import_eur_per_kwh, 0.34);
    assert_eq!(
        *fake.puts.lock().unwrap(),
        0,
        "a suggestion is not published"
    );
}

#[tokio::test(start_paused = true)]
async fn an_automatic_run_converges_and_updates_one_event_in_place() {
    let fake = Fake::new(Some(chrono::Duration::seconds(30)));
    let mut run = start(&fake, request(1.0), target(44.0)).await.unwrap();
    run.rounds_asked = 3;
    let run = run_rounds(&fake, run, 3, Arc::new(AtomicBool::new(false)))
        .await
        .unwrap();

    // Round 1: +0.04 → 42 kW (gap −2, the hour answered −250 kW per EUR/kWh, gain 0.7/250).
    // Round 2: 0.0028 × −2 = −0.0056 → 0.33 → 44.5 kW, gap 0.5 kW, below the 1 kW threshold.
    assert_eq!(run.state, RunState::Done);
    assert_eq!(run.stop_reason, Some(StopReason::TargetReached));
    assert_eq!(run.rounds.len(), 2);
    assert_eq!(
        *fake.puts.lock().unwrap(),
        2,
        "one event, updated once per round"
    );
    assert_eq!(fake.price(), 0.33);
    let means: Vec<f64> = run.means().into_iter().map(|m| m.unwrap()).collect();
    for (got, want) in means.iter().zip([8.0, 2.0, 0.5]) {
        assert!((got - want).abs() < 1e-9, "means {means:?}");
    }
    assert!((run.gains[0] - 0.0028).abs() < 1e-9);
    assert!(run.rounds.iter().all(|r| !r.partial));
    assert_eq!(
        run.rounds[0].replan.as_ref().unwrap().label,
        "3 of 3 VENs replanned"
    );
}

#[tokio::test(start_paused = true)]
async fn a_round_whose_vens_do_not_all_replan_is_measured_partial_after_the_timeout() {
    let fake = Fake::new(None);
    let run = start(&fake, request(0.1), target(44.0)).await.unwrap();
    let before = fake.now();
    let run = run_rounds(&fake, run, 1, Arc::new(AtomicBool::new(false)))
        .await
        .unwrap();
    let round = &run.rounds[0];
    assert!(round.partial);
    assert_eq!(
        round.replan.as_ref().unwrap().label,
        "2 of 3 VENs replanned"
    );
    assert!(fake.now() - before >= REPLAN_TIMEOUT);
    // A single accepted round leaves the next suggestion waiting.
    assert_eq!(run.state, RunState::Suggesting);
    assert!(!run.suggestion.is_empty());
}

#[tokio::test(start_paused = true)]
async fn every_step_is_saved_so_a_reload_sees_the_waiting_round() {
    let fake = Fake::new(Some(chrono::Duration::seconds(30)));
    let run = start(&fake, request(0.1), target(44.0)).await.unwrap();
    run_rounds(&fake, run, 1, Arc::new(AtomicBool::new(false)))
        .await
        .unwrap();
    let states: Vec<RunState> = fake.saves.lock().unwrap().iter().map(|r| r.state).collect();
    assert_eq!(
        states,
        vec![
            RunState::Suggesting,
            RunState::Waiting,
            RunState::Suggesting
        ]
    );
}

#[tokio::test(start_paused = true)]
async fn a_stopped_run_publishes_nothing_more() {
    let fake = Fake::new(Some(chrono::Duration::seconds(30)));
    let run = start(&fake, request(0.1), target(44.0)).await.unwrap();
    let run = run_rounds(&fake, run, 3, Arc::new(AtomicBool::new(true)))
        .await
        .unwrap();
    assert_eq!(run.state, RunState::Stopped);
    assert_eq!(*fake.puts.lock().unwrap(), 0);
}

#[tokio::test(start_paused = true)]
async fn undo_deletes_the_event_and_closes_the_run() {
    let fake = Fake::new(Some(chrono::Duration::seconds(30)));
    let run = start(&fake, request(0.1), target(44.0)).await.unwrap();
    let run = undo(&fake, run).await.unwrap();
    assert!(*fake.deleted.lock().unwrap());
    assert_eq!(run.state, RunState::Undone);
    assert!(run.suggestion.is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_run_with_no_complete_hour_stops_at_once_with_nothing_to_steer() {
    let fake = Fake::new(Some(chrono::Duration::seconds(30)));
    let elsewhere = vec![TargetSlot {
        start: t("2026-12-25T17:00:00Z"),
        end: t("2026-12-25T18:00:00Z"),
        target_kw: 10.0,
    }];
    let run = start(&fake, request(1.0), elsewhere).await.unwrap();
    assert_eq!(run.state, RunState::Done);
    assert_eq!(run.stop_reason, Some(StopReason::NothingToSteer));
}
