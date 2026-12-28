use super::*;
use crate::fleet_plan::PlanSlot;
use chrono::Duration;

fn t(quarter: i64) -> DateTime<Utc> {
    DateTime::from_timestamp(1_766_570_400 + quarter * 900, 0).unwrap()
}

/// A plan from quarter 0 on a 15-minute grid, `import` kW net in every slot.
fn plan(ven: &str, import: &[f64]) -> StoredPlan {
    StoredPlan {
        ven_name: ven.into(),
        plan_id: format!("plan-{ven}"),
        created_at: t(0) - Duration::minutes(5),
        slots: import
            .iter()
            .enumerate()
            .map(|(i, &kw)| PlanSlot {
                start: t(i as i64),
                end: t(i as i64 + 1),
                net_import_kw: kw.max(0.0),
                net_export_kw: (-kw).max(0.0),
                ..Default::default()
            })
            .collect(),
        payload: serde_json::Value::Null,
    }
}

fn flex(lowest: &[f64], highest: f64) -> Flexibility {
    Flexibility {
        published_at: t(0),
        plan_id: "plan".into(),
        slots: lowest
            .iter()
            .enumerate()
            .map(|(i, &up_kw)| FlexibilitySlot {
                ts: t(i as i64),
                up_kw,
                down_kw: highest,
            })
            .collect(),
    }
}

#[test]
fn reach_is_the_mean_over_the_slots_in_the_hour_and_none_without_slots() {
    let f = flex(&[1.0, 3.0, 2.0, 2.0, 9.0], 11.0);
    assert_eq!(reach(&f, t(0), t(4)), (Some(2.0), Some(11.0)));
    assert_eq!(reach(&f, t(8), t(12)), (None, None));
}

#[test]
fn hours_puts_each_vens_plan_and_reach_on_the_hour_grid() {
    let plans = vec![plan("ven-1", &[6.0; 8]), plan("ven-2", &[2.0; 8])];
    let flex = BTreeMap::from([("ven-1".to_string(), flex(&[1.0; 8], 11.0))]);
    let vens = vec!["ven-1".to_string(), "ven-2".to_string()];
    let got = hours(&plans, &flex, &vens, &[(t(0), t(4)), (t(4), t(8))], t(0));
    assert_eq!(got.len(), 2);
    let ven1 = &got[1].vens[0];
    assert_eq!(
        (ven1.planned_kw, ven1.lowest_kw, ven1.highest_kw),
        (Some(6.0), Some(1.0), Some(11.0))
    );
    assert_eq!(ven1.room_kw(), 5.0);
    let ven2 = &got[1].vens[1];
    assert_eq!((ven2.planned_kw, ven2.lowest_kw), (Some(2.0), None));
    assert_eq!(ven2.room_kw(), 0.0, "no flexibility published: no room");
}

#[test]
fn room_never_asks_for_export_and_is_zero_when_the_plan_is_at_its_floor() {
    let h = |planned, lowest| VenHour {
        ven: "v".into(),
        planned_kw: Some(planned),
        lowest_kw: Some(lowest),
        highest_kw: None,
    };
    assert_eq!(h(4.0, -3.0).room_kw(), 4.0);
    assert_eq!(h(4.0, -3.0).floor_kw(), Some(0.0));
    assert_eq!(h(1.0, 1.5).room_kw(), 0.0);
}
