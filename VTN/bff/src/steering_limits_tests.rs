use super::*;
use crate::steering_flexibility::VenHour;
use chrono::Duration;

fn t(h: i64) -> DateTime<Utc> {
    DateTime::from_timestamp(1_766_570_400, 0).unwrap() + Duration::hours(h)
}

fn ven(name: &str, planned: f64, lowest: f64) -> VenHour {
    VenHour {
        ven: name.into(),
        planned_kw: Some(planned),
        lowest_kw: Some(lowest),
        highest_kw: Some(20.0),
    }
}

fn hour(vens: Vec<VenHour>) -> HourFlexibility {
    HourFlexibility {
        start: t(0),
        end: t(1),
        vens,
    }
}

fn target(kw: f64) -> Vec<TargetSlot> {
    vec![TargetSlot {
        start: t(0),
        end: t(1),
        target_kw: kw,
    }]
}

#[test]
fn split_shares_the_excess_by_room() {
    // 10 kW above the target; A has 8 kW of room, B 4 kW.
    let hours = vec![hour(vec![ven("A", 10.0, 2.0), ven("B", 6.0, 2.0)])];
    let got = split(&hours, &target(6.0), &[], 0.5, SplitRule::ByRoom);
    assert_eq!(got.len(), 1);
    assert_eq!(got[0].limit_of("A"), Some(3.3));
    assert_eq!(got[0].limit_of("B"), Some(2.6));
    assert_eq!(got[0].fleet_limit_kw, 6.0);
    assert_eq!(got[0].shortfall_kw, 0.0);
}

#[test]
fn split_holds_every_ven_at_its_floor_and_reports_the_rest_as_shortfall() {
    let hours = vec![hour(vec![ven("A", 10.0, 7.0), ven("B", 6.0, -2.0)])];
    let got = split(&hours, &target(2.0), &[], 0.5, SplitRule::ByRoom);
    assert_eq!(got[0].limit_of("A"), Some(7.0));
    assert_eq!(
        got[0].limit_of("B"),
        Some(0.0),
        "an import limit never asks for export"
    );
    assert!((got[0].shortfall_kw - 5.0).abs() < 1e-9);
}

#[test]
fn split_leaves_an_hour_within_the_threshold_alone_and_keeps_limits_it_had() {
    let hours = vec![hour(vec![ven("A", 6.3, 2.0)])];
    assert!(split(&hours, &target(6.0), &[], 0.5, SplitRule::ByRoom).is_empty());
    let held = vec![HourLimits {
        start: t(0),
        end: t(1),
        fleet_limit_kw: 6.0,
        limits: vec![VenLimit {
            ven: "A".into(),
            limit_kw: 6.0,
        }],
        shortfall_kw: 0.0,
    }];
    assert_eq!(
        split(&hours, &target(6.0), &held, 0.5, SplitRule::ByRoom),
        held
    );
}

#[test]
fn split_never_loosens_a_limit_within_a_run() {
    let held = vec![HourLimits {
        start: t(0),
        end: t(1),
        fleet_limit_kw: 4.0,
        limits: vec![VenLimit {
            ven: "A".into(),
            limit_kw: 3.0,
        }],
        shortfall_kw: 0.0,
    }];
    // The VEN replanned above its limit (it could not meet it): the next split must not raise it.
    let hours = vec![hour(vec![ven("A", 5.0, 1.0)])];
    assert_eq!(
        split(&hours, &target(4.0), &held, 0.5, SplitRule::ByRoom)[0].limit_of("A"),
        Some(3.0)
    );
}

#[test]
fn unserved_kwh_sums_the_planned_import_above_each_limit() {
    let limits = split(
        &[hour(vec![ven("A", 10.0, 7.0), ven("B", 6.0, 2.0)])],
        &target(9.0),
        &[],
        0.5,
        SplitRule::ByRoom,
    );
    // After the round: A still plans 8 kW against its 7 kW limit, B meets its own.
    let after = vec![hour(vec![ven("A", 8.0, 7.0), ven("B", 2.0, 2.0)])];
    assert!((unserved_kwh(&after, &limits) - 1.0).abs() < 1e-9);
}

#[test]
fn split_common_finds_one_cap_whose_imports_sum_to_the_target() {
    // A plans 10, B 6, both could reach 2: under a cap of 4 they import 4 + 4 = 8.
    let hours = vec![hour(vec![ven("A", 10.0, 2.0), ven("B", 6.0, 2.0)])];
    let got = split(&hours, &target(8.0), &[], 0.5, SplitRule::Common);
    assert_eq!(got[0].limit_of("A"), Some(4.0));
    assert_eq!(got[0].limit_of("B"), Some(4.0));
    assert_eq!(got[0].shortfall_kw, 0.0);
    // A cap above a VEN's plan leaves it alone: target 12 is met with A at 6, B at its plan of 6.
    let got = split(&hours, &target(12.0), &[], 0.5, SplitRule::Common);
    assert_eq!(got[0].limit_of("A"), Some(6.0));
}

#[test]
fn split_common_stops_at_the_lowest_floor_and_reports_what_the_cap_cannot_bring_down() {
    // A cannot go below 7: the cap goes to 1 (B's floor); A still imports 7, B 1: 6 above 2.
    let hours = vec![hour(vec![ven("A", 10.0, 7.0), ven("B", 6.0, 1.0)])];
    let got = split(&hours, &target(2.0), &[], 0.5, SplitRule::Common);
    assert_eq!(got[0].limit_of("B"), Some(1.0));
    assert!((got[0].shortfall_kw - 6.0).abs() < 1e-9);
}

#[test]
fn split_common_never_loosens_its_cap_within_a_run() {
    let hours = vec![hour(vec![ven("A", 10.0, 2.0), ven("B", 6.0, 2.0)])];
    let first = split(&hours, &target(8.0), &[], 0.5, SplitRule::Common);
    let looser = split(&hours, &target(12.0), &first, 0.5, SplitRule::Common);
    assert_eq!(looser[0].limit_of("A"), Some(4.0));
}
