use chrono::{DateTime, Utc};

use super::*;
use crate::steering_advice::{AdvisorSettings, HourPrices, SuggestedHour};
use crate::steering_gap::GapRow;
use crate::steering_limits::VenLimit;
use crate::steering_run::{Round, RunState, Strategy};

fn t(s: &str) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339(s).unwrap().with_timezone(&Utc)
}

fn gap(planned_kw: f64) -> Gap {
    Gap {
        rows: vec![GapRow {
            start: t("2026-12-28T17:00:00Z"),
            end: t("2026-12-28T18:00:00Z"),
            target_kw: 44.0,
            planned_kw: Some(planned_kw),
            gap_kw: Some(planned_kw - 44.0),
            contributing_vens: 3,
            complete: true,
        }],
        mean_abs_gap_kw: Some((planned_kw - 44.0).abs()),
        complete_rows: 1,
        steered_vens: 3,
    }
}

fn prices(import: f64) -> HourPrices {
    HourPrices {
        start: t("2026-12-28T17:00:00Z"),
        end: t("2026-12-28T18:00:00Z"),
        import_eur_per_kwh: import,
        export_eur_per_kwh: None,
    }
}

fn run() -> Run {
    Run {
        id: 12,
        created_at: t("2026-12-28T10:00:00Z"),
        event_id: "ev".into(),
        vens: vec!["ven-4".into()],
        target: vec![],
        settings: AdvisorSettings::default(),
        threshold_kw: 1.0,
        rounds_asked: 1,
        state: RunState::Done,
        stop_reason: None,
        note: None,
        baseline: gap(52.0),
        hours: vec![],
        gains: vec![],
        suggestion: vec![],
        rounds: vec![Round {
            n: 1,
            published_at: t("2026-12-28T10:01:00Z"),
            changes: vec![SuggestedHour {
                start: t("2026-12-28T17:00:00Z"),
                end: t("2026-12-28T18:00:00Z"),
                gap_kw: Some(8.0),
                gain: 0.005,
                from: prices(0.30),
                to: prices(0.34),
                limited: false,
            }],
            replan: None,
            partial: false,
            measured_at: Some(t("2026-12-28T10:03:00Z")),
            gap: Some(gap(45.0)),
            limits: vec![HourLimits {
                start: t("2026-12-28T17:00:00Z"),
                end: t("2026-12-28T18:00:00Z"),
                fleet_limit_kw: 44.0,
                limits: vec![VenLimit {
                    ven: "ven-4".into(),
                    limit_kw: 44.0,
                }],
                shortfall_kw: 0.5,
            }],
            unserved_kwh: Some(1.0),
        }],
        frozen: true,
        strategy: Strategy::Both,
        limit_events: vec![],
        limits: vec![],
        limit_suggestion: vec![],
    }
}

#[test]
fn run_csv_has_the_baseline_and_a_row_per_round_and_hour() {
    let csv = run_csv(&run());
    let lines: Vec<&str> = csv.lines().collect();
    assert_eq!(lines[0], CSV_HEADER);
    assert_eq!(
        lines[1],
        "12,0,,2026-12-28T10:00:00+00:00,false,true,both,2026-12-28T17:00:00+00:00,44.000,52.000,8.000,,,,,,"
    );
    assert_eq!(
        lines[2],
        "12,1,2026-12-28T10:01:00+00:00,2026-12-28T10:03:00+00:00,false,true,both,2026-12-28T17:00:00+00:00,44.000,45.000,1.000,0.300,0.340,false,44.000,0.500,1.000"
    );
    assert_eq!(lines.len(), 3);
}

#[test]
fn run_summary_names_the_run_and_its_last_gap() {
    let s = run_summary(&run());
    assert_eq!(s["id"], 12);
    assert_eq!(s["frozen"], true);
    assert_eq!(s["strategy"], "both");
    assert_eq!(s["lastUnservedKwh"], 1.0);
    assert_eq!(s["rounds"], 1);
    assert_eq!(s["baselineGapKw"], 8.0);
    assert_eq!(s["lastGapKw"], 1.0);
}
