use super::*;
use chrono::Duration;

fn t(quarter: i64) -> DateTime<Utc> {
    DateTime::from_timestamp(1_766_570_400 + quarter * 900, 0).unwrap()
}

/// A plan from quarter 0 on a 15-minute grid: per slot (net kW, EV kW), tariff 0.30 import.
fn plan(id: &str, slots: &[(f64, f64)]) -> StoredPlan {
    StoredPlan {
        ven_name: "ven-1".into(),
        plan_id: id.into(),
        created_at: t(0) - Duration::minutes(5),
        slots: slots
            .iter()
            .enumerate()
            .map(|(i, &(net, ev))| PlanSlot {
                start: t(i as i64),
                end: t(i as i64 + 1),
                net_import_kw: net.max(0.0),
                net_export_kw: (-net).max(0.0),
                import_tariff_eur_kwh: Some(0.30),
                export_tariff_eur_kwh: Some(0.08),
                import_cap_kw: None,
                export_cap_kw: None,
                planned_kw_by_asset: BTreeMap::from([("ev".to_string(), ev)]),
            })
            .collect(),
        payload: serde_json::Value::Null,
    }
}

fn grid() -> Vec<(DateTime<Utc>, DateTime<Utc>)> {
    vec![(t(0), t(4)), (t(4), t(8)), (t(8), t(12))]
}

#[test]
fn ven_effect_shows_an_ev_shifted_from_one_hour_to_the_next() {
    // Before: the EV charges 7 kW in hour 0. After: in hour 1. Hour 2 only the after plan covers.
    let before = plan(
        "p1",
        &[(8.0, 7.0); 4]
            .iter()
            .chain(&[(1.0, 0.0); 4])
            .copied()
            .collect::<Vec<_>>(),
    );
    let after = plan(
        "p2",
        &[(1.0, 0.0); 4]
            .iter()
            .chain(&[(8.0, 7.0); 4])
            .chain(&[(1.0, 0.0); 4])
            .copied()
            .collect::<Vec<_>>(),
    );
    let e = ven_effect("ven-1", Some(&before), Some(&after), &grid());
    assert!(e.replanned);
    assert_eq!(e.hours.len(), 2, "hour 2 is not in both plans");
    assert_eq!((e.hours[0].before_kw, e.hours[0].after_kw), (8.0, 1.0));
    assert_eq!(
        e.assets,
        vec![AssetMove {
            asset: "ev".into(),
            added_kwh: 7.0,
            removed_kwh: 7.0,
        }]
    );
    assert!(e.net_change_kwh.abs() < 1e-9);
    assert!(
        e.extra_cost_eur.unwrap().abs() < 1e-9,
        "same tariff both hours: a shift costs nothing"
    );
}

#[test]
fn ven_effect_prices_each_plan_at_its_own_tariffs() {
    let before = plan("p1", &[(4.0, 0.0); 4]);
    let mut after = plan("p2", &[(4.0, 0.0); 4]);
    for s in &mut after.slots {
        s.import_tariff_eur_kwh = Some(0.40);
    }
    let e = ven_effect("ven-1", Some(&before), Some(&after), &grid());
    assert!(
        (e.extra_cost_eur.unwrap() - 0.4).abs() < 1e-9,
        "4 kWh at 0.10 EUR/kWh more"
    );
    assert!(e.assets.is_empty());
}

#[test]
fn ven_effect_without_a_plan_before_compares_nothing() {
    let after = plan("p2", &[(4.0, 0.0); 4]);
    let e = ven_effect("ven-1", None, Some(&after), &grid());
    assert!(e.replanned && e.hours.is_empty() && e.extra_cost_eur.is_none());
}

#[test]
fn ven_effect_with_no_hour_both_plans_cover_knows_no_cost() {
    let before = plan("p1", &[(4.0, 0.0); 4]);
    let mut after = plan("p2", &[(4.0, 0.0); 4]);
    for s in &mut after.slots {
        s.start += Duration::hours(1);
        s.end += Duration::hours(1);
    }
    let e = ven_effect("ven-1", Some(&before), Some(&after), &grid()[..1]);
    assert!(e.hours.is_empty());
    assert_eq!(e.extra_cost_eur, None);
    assert_eq!(
        freedom(&[e], 4.0, None).extra_cost_eur,
        None,
        "nothing compared, no fleet cost"
    );
}

#[test]
fn ven_hours_touched_counts_each_interval_hour_once_per_targeted_ven() {
    assert_eq!(ven_hours_touched(&[(t(0), t(4)), (t(4), t(8))], 5), 10.0);
}

#[test]
fn envelope_cut_is_the_reachable_import_a_limit_takes_away() {
    let flex = BTreeMap::from([(
        "ven-1".to_string(),
        Flexibility {
            published_at: t(0),
            plan_id: "p".into(),
            slots: (0..4)
                .map(|i| crate::steering_flexibility::FlexibilitySlot {
                    ts: t(i),
                    up_kw: -2.0,
                    down_kw: 11.0,
                })
                .collect(),
        },
    )]);
    let vens = vec!["ven-1".to_string(), "ven-9".to_string()];
    assert_eq!(
        envelope_cut_kwh(&[(t(0), t(4), 3.0)], &vens, &flex),
        Some(8.0)
    );
    assert_eq!(
        envelope_cut_kwh(&[(t(0), t(4), 30.0)], &vens, &flex),
        Some(0.0)
    );
    assert_eq!(envelope_cut_kwh(&[(t(8), t(12), 3.0)], &vens, &flex), None);
}

#[test]
fn effect_sums_the_fleet_over_the_vens_both_plans_cover_and_targets_every_ven_when_none_is_named() {
    let mut b2 = plan("q1", &[(2.0, 0.0); 4]);
    b2.ven_name = "ven-2".into();
    let mut a2 = plan("q2", &[(1.0, 0.0); 4]);
    a2.ven_name = "ven-2".into();
    let before = vec![plan("p1", &[(8.0, 7.0); 4]), b2];
    let after = vec![plan("p2", &[(1.0, 0.0); 4]), a2];
    let intervals = [(t(0), t(4))];
    let signal = Signal {
        since: t(0),
        vens: &[],
        intervals: &intervals,
        limits: &[],
    };
    let known = vec![
        "ven-1".to_string(),
        "ven-2".to_string(),
        "ven-3".to_string(),
    ];
    let e = effect(&signal, &before, &after, &known, &BTreeMap::new(), &grid());
    assert_eq!(e.vens.len(), 3, "an empty target list reaches every VEN");
    assert_eq!(
        e.fleet,
        vec![FleetHour {
            start: t(0),
            end: t(4),
            before_kw: 10.0,
            after_kw: 2.0,
            vens: 2,
        }]
    );
    assert_eq!(e.freedom.ven_hours_touched, 3.0);
    assert_eq!(e.freedom.envelope_cut_kwh, None, "a tariff has no envelope");
    assert!(!e.vens[2].replanned, "ven-3 has no plan at all");
}

#[test]
fn hour_grid_is_hourly_from_the_next_full_hour_and_at_most_two_days() {
    let grid = hour_grid(t(0) + Duration::minutes(20), 100);
    assert_eq!(grid.len(), EFFECT_HOURS);
    assert_eq!(grid[0], (t(4), t(8)));
    assert!(grid.windows(2).all(|w| w[0].1 == w[1].0));
}

/// A plan in 10-minute slots from `offset_min` past the grid start: net `kw(i)` in slot i.
fn offset_plan(id: &str, offset_min: i64, n: i64, kw: impl Fn(i64) -> f64) -> StoredPlan {
    let mut p = plan(id, &[]);
    p.slots = (0..n)
        .map(|i| PlanSlot {
            start: t(0) + Duration::minutes(offset_min + 10 * i),
            end: t(0) + Duration::minutes(offset_min + 10 * (i + 1)),
            net_import_kw: kw(i),
            import_tariff_eur_kwh: Some(0.30),
            export_tariff_eur_kwh: Some(0.08),
            ..PlanSlot::default()
        })
        .collect();
    p
}

#[test]
fn ven_effect_compares_an_hour_whose_slots_cross_its_edges() {
    // The VENs' plans run 10- and 15-minute slots from the minute they were made (:35, :45), so
    // slots cross the hour's edges. Hour 1 (60-120 min) is covered by slots from 55 to 125 min:
    // each counts with the part of it inside the hour.
    let before = offset_plan("p1", -5, 20, |_| 2.0);
    let after = offset_plan("p2", -5, 20, |i| if i == 6 { 8.0 } else { 2.0 });
    let e = ven_effect("ven-1", Some(&before), Some(&after), &grid()[..2]);
    assert_eq!(
        e.hours.len(),
        2,
        "both hours are covered, though no slot starts on them"
    );
    // Slot 6 runs 55-65 min: 5 minutes in hour 0, 5 in hour 1, each +6 kW for 5 of 60 minutes.
    assert!(
        (e.hours[0].after_kw - 2.5).abs() < 1e-9,
        "{}",
        e.hours[0].after_kw
    );
    assert!(
        (e.hours[1].after_kw - 2.5).abs() < 1e-9,
        "{}",
        e.hours[1].after_kw
    );
    assert!((e.net_change_kwh - 1.0).abs() < 1e-9, "10 minutes at +6 kW");
}
