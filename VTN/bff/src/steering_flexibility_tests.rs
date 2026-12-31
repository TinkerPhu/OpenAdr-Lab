use super::*;

fn t(quarter: i64) -> DateTime<Utc> {
    DateTime::from_timestamp(1_766_570_400 + quarter * 900, 0).unwrap()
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
