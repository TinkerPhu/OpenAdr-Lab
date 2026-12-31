//! The signals each VEN planned with, read from the plan it adopted: the import and export price
//! and the effective import and export capacity limit of every slot.
//!
//! `fleet_signals` says what the VTN announced. Where it announced nothing, a VEN still plans: it
//! fills the unannounced hours itself (its stale-rate policy, `StaleRatePolicy` in the VEN), and
//! every slot of the plan it publishes carries the price it planned with and the limit it held to
//! (its subscription, or a capacity event). This turns those slots into bands, so the cockpit and
//! the Fleet page can draw what the fleet assumes beside what it was told, and the Steering page's
//! plan card the signals each plan, before and after a publish, was made with.
//!
//! It only reads the VEN's own answer (asset-competence-assurance): the BFF does not estimate a
//! tariff of its own. Bands are shaped like `fleet_signals::SignalBand` so one grouping and one
//! row builder in the UI serve both.

use chrono::{DateTime, Utc};

use crate::fleet_plan::{PlanSlot, StoredPlan};
use crate::fleet_signals::SignalBand;

/// The name every assumed band carries, so the UI labels it apart from an announced event.
pub const ASSUMED_EVENT_NAME: &str = "assumed by the VEN";

/// The price (`PRICE`, `EXPORT_PRICE`) and limit (`IMPORT_CAPACITY_LIMIT`,
/// `EXPORT_CAPACITY_LIMIT`) bands of one plan inside `[from, to)`: runs of back-to-back slots with
/// the same value become one band, a slot without a value ends a run, and each band is clipped to
/// the window.
pub fn plan_signal_bands(
    plan: &StoredPlan,
    from: DateTime<Utc>,
    to: DateTime<Utc>,
) -> Vec<SignalBand> {
    let mut slots: Vec<&PlanSlot> = plan.slots.iter().filter(|s| s.end > s.start).collect();
    slots.sort_by_key(|s| s.start);
    let mut bands = runs(&slots, from, to, "PRICE", |s| s.import_tariff_eur_kwh);
    bands.extend(runs(&slots, from, to, "EXPORT_PRICE", |s| {
        s.export_tariff_eur_kwh
    }));
    bands.extend(runs(&slots, from, to, "IMPORT_CAPACITY_LIMIT", |s| {
        s.import_cap_kw
    }));
    bands.extend(runs(&slots, from, to, "EXPORT_CAPACITY_LIMIT", |s| {
        s.export_cap_kw
    }));
    bands
}

fn runs(
    slots: &[&PlanSlot],
    from: DateTime<Utc>,
    to: DateTime<Utc>,
    payload_type: &str,
    price: fn(&PlanSlot) -> Option<f64>,
) -> Vec<SignalBand> {
    let mut out: Vec<(DateTime<Utc>, DateTime<Utc>, f64)> = Vec::new();
    for s in slots {
        let Some(value) = price(s) else { continue };
        match out.last_mut() {
            Some(last) if last.1 == s.start && last.2 == value => last.1 = s.end,
            _ => out.push((s.start, s.end, value)),
        }
    }
    out.into_iter()
        .filter_map(|(start, end, value)| {
            let (start, end) = (start.max(from), end.min(to));
            (end > start).then(|| SignalBand {
                from: start,
                to: end,
                event_id: String::new(),
                event_name: Some(ASSUMED_EVENT_NAME.to_string()),
                payload_type: payload_type.to_string(),
                value: Some(value),
                units_declared_by: None,
                refused: None,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    fn t(h: u32, m: u32) -> DateTime<Utc> {
        DateTime::parse_from_rfc3339(&format!("2026-12-29T{h:02}:{m:02}:00Z"))
            .unwrap()
            .with_timezone(&Utc)
    }

    fn slot(h: u32, m0: u32, m1: u32, import: Option<f64>, export: Option<f64>) -> PlanSlot {
        PlanSlot {
            start: t(h, m0),
            end: t(h, m1),
            import_tariff_eur_kwh: import,
            export_tariff_eur_kwh: export,
            ..Default::default()
        }
    }

    fn plan(slots: Vec<PlanSlot>) -> StoredPlan {
        StoredPlan {
            ven_name: "ven-1".into(),
            plan_id: "p".into(),
            created_at: t(9, 0),
            slots,
            payload: Value::Null,
        }
    }

    fn summary(bands: &[SignalBand]) -> Vec<(&str, DateTime<Utc>, DateTime<Utc>, f64)> {
        bands
            .iter()
            .map(|b| (b.payload_type.as_str(), b.from, b.to, b.value.unwrap()))
            .collect()
    }

    #[test]
    fn plan_signal_bands_merge_equal_back_to_back_slots_per_direction() {
        let p = plan(vec![
            slot(10, 0, 30, Some(0.2), Some(0.05)),
            slot(10, 30, 59, Some(0.2), Some(0.06)),
            slot(10, 59, 59, Some(9.0), None), // empty slot: ignored
        ]);
        let bands = plan_signal_bands(&p, t(0, 0), t(23, 0));
        assert_eq!(
            summary(&bands),
            vec![
                ("PRICE", t(10, 0), t(10, 59), 0.2),
                ("EXPORT_PRICE", t(10, 0), t(10, 30), 0.05),
                ("EXPORT_PRICE", t(10, 30), t(10, 59), 0.06),
            ]
        );
        assert!(bands
            .iter()
            .all(|b| b.event_name.as_deref() == Some(ASSUMED_EVENT_NAME)));
    }

    #[test]
    fn plan_signal_bands_end_a_run_at_a_slot_without_a_price_and_clip_to_the_window() {
        let p = plan(vec![
            slot(10, 0, 20, Some(0.2), None),
            slot(10, 20, 40, None, None),
            slot(10, 40, 59, Some(0.2), None),
        ]);
        let bands = plan_signal_bands(&p, t(10, 10), t(10, 50));
        assert_eq!(
            summary(&bands),
            vec![
                ("PRICE", t(10, 10), t(10, 20), 0.2),
                ("PRICE", t(10, 40), t(10, 50), 0.2),
            ]
        );
    }

    #[test]
    fn plan_signal_bands_carry_the_limits_the_plan_held_to() {
        let mut capped = slot(10, 0, 30, Some(0.2), None);
        capped.import_cap_kw = Some(11.0);
        capped.export_cap_kw = Some(8.0);
        let mut tighter = slot(10, 30, 59, Some(0.2), None);
        tighter.import_cap_kw = Some(5.0);
        tighter.export_cap_kw = Some(8.0);
        let bands = plan_signal_bands(&plan(vec![capped, tighter]), t(0, 0), t(23, 0));
        let limits: Vec<_> = summary(&bands)
            .into_iter()
            .filter(|b| b.0.ends_with("CAPACITY_LIMIT"))
            .collect();
        assert_eq!(
            limits,
            vec![
                ("IMPORT_CAPACITY_LIMIT", t(10, 0), t(10, 30), 11.0),
                ("IMPORT_CAPACITY_LIMIT", t(10, 30), t(10, 59), 5.0),
                ("EXPORT_CAPACITY_LIMIT", t(10, 0), t(10, 59), 8.0),
            ]
        );
    }

    #[test]
    fn plan_signal_bands_of_a_plan_that_predates_tariffs_are_empty() {
        let p = plan(vec![slot(10, 0, 30, None, None)]);
        assert!(plan_signal_bands(&p, t(0, 0), t(23, 0)).is_empty());
    }
}
