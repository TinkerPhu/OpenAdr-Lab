//! Which events a publish from the Steering editor replaces.
//!
//! The editor publishes one daily pattern that repeats forever. So that the chosen VENs end up with
//! exactly that signal, and no older event of the same kind lingers under it, a publish removes
//! every event that is still active, carries a signal of the same kind (a tariff: `PRICE` /
//! `EXPORT_PRICE`; a limit: the capacity limits), and reaches only chosen VENs. An expired event
//! stays: it is history, and the VENs no longer act on it. An event that also reaches VENs outside
//! the choice stays too, because deleting it would take their signal away; the new event wins over
//! it for the chosen VENs by its priority (the editor publishes above every event it competes with).
//!
//! When an event runs is decided by `lab_core::event_timing::timed_intervals` (the receivers'
//! rule, including the 2000-interval cap), and whom it reaches by `ven_targets`. This module only
//! combines the two; it calls nothing.

use chrono::{DateTime, Utc};
use lab_core::event_timing::{timed_intervals, OadrEvent};
use serde::Serialize;

use crate::fleet_signals::{event_payload_types, event_targets};
use crate::ven_targets::{reached_vens, VenTargets};

/// An event a publish removes, with the VENs it reached.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReplacedEvent {
    #[serde(rename = "eventID")]
    pub event_id: String,
    pub event_name: Option<String>,
    pub vens: Vec<String>,
}

/// Is `ev` still in force at or after `now`: does a receiver, unrolling it from `now` (GB-79),
/// find any interval that ends later?
pub fn is_active(ev: &OadrEvent, now: DateTime<Utc>) -> bool {
    timed_intervals(ev, now).iter().any(|t| t.end > now)
}

/// The events a publish of `types` to `chosen` removes (see the module comment). `chosen` empty is
/// the whole fleet; `known` is every VEN the BFF knows, with their targets in `map`.
pub fn replaced_events(
    events: &[OadrEvent],
    types: &[String],
    chosen: &[String],
    known: &[String],
    map: &VenTargets,
    now: DateTime<Utc>,
) -> Vec<ReplacedEvent> {
    events
        .iter()
        .filter(|ev| event_payload_types(ev).iter().any(|t| types.contains(t)))
        .filter(|ev| is_active(ev, now))
        .filter_map(|ev| {
            let vens = reached_vens(&event_targets(ev), known, map);
            let only_chosen = chosen.is_empty() || vens.iter().all(|v| chosen.contains(v));
            (!vens.is_empty() && only_chosen).then(|| ReplacedEvent {
                event_id: ev.id.to_string(),
                event_name: ev.content.event_name.clone(),
                vens,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn t(s: &str) -> DateTime<Utc> {
        DateTime::parse_from_rfc3339(s).unwrap().with_timezone(&Utc)
    }

    /// An hourly event of `payload` from `start`, `hours` long, repeating for `duration`.
    fn event(
        id: &str,
        payload: &str,
        start: &str,
        hours: u32,
        duration: Option<&str>,
        targets: &[&str],
    ) -> OadrEvent {
        let s = t(start);
        let intervals: Vec<_> = (0..hours)
            .map(|h| {
                json!({
                    "id": h,
                    "intervalPeriod": { "start": (s + chrono::Duration::hours(h.into())).to_rfc3339(), "duration": "PT1H" },
                    "payloads": [{ "type": payload, "values": [0.2] }],
                })
            })
            .collect();
        let mut ev = json!({
            "id": id,
            "programID": "p",
            "eventName": id,
            "createdDateTime": "2026-12-01T00:00:00Z",
            "modificationDateTime": "2026-12-01T00:00:00Z",
            "intervalPeriod": { "start": s.to_rfc3339() },
            "intervals": intervals,
            "targets": targets,
        });
        if let Some(d) = duration {
            ev["duration"] = json!(d);
        }
        serde_json::from_value(ev).unwrap()
    }

    const NOW: &str = "2026-12-31T14:20:00Z";
    fn known() -> Vec<String> {
        ["ven-1", "ven-2", "ven-3"].map(String::from).to_vec()
    }
    fn tariff() -> Vec<String> {
        vec!["PRICE".into(), "EXPORT_PRICE".into()]
    }
    fn ids(r: &[ReplacedEvent]) -> Vec<&str> {
        r.iter().map(|e| e.event_id.as_str()).collect()
    }

    /// GB-79: a daily tariff published months ago is still in force, however many intervals lie
    /// behind it; before, it counted as ended 2000 hours after its start.
    #[test]
    fn is_active_holds_for_a_persistent_tariff_published_months_ago() {
        let old = event(
            "daily",
            "PRICE",
            "2026-09-23T00:00:00Z",
            24,
            Some("P9999Y"),
            &[],
        );
        assert!(is_active(&old, t(NOW)));
        let week = event(
            "week",
            "PRICE",
            "2026-09-23T00:00:00Z",
            24,
            Some("P7D"),
            &[],
        );
        assert!(!is_active(&week, t(NOW)));
    }

    #[test]
    fn replaced_events_are_the_active_ones_of_the_same_kind() {
        let events = vec![
            event(
                "daily",
                "PRICE",
                "2026-12-20T00:00:00Z",
                24,
                Some("P9999Y"),
                &[],
            ),
            event("expired", "PRICE", "2026-12-30T00:00:00Z", 24, None, &[]),
            event(
                "later",
                "EXPORT_PRICE",
                "2027-01-02T00:00:00Z",
                2,
                None,
                &[],
            ),
            event(
                "limit",
                "IMPORT_CAPACITY_LIMIT",
                "2026-12-31T00:00:00Z",
                24,
                None,
                &[],
            ),
        ];
        let r = replaced_events(
            &events,
            &tariff(),
            &[],
            &known(),
            &VenTargets::new(),
            t(NOW),
        );
        assert_eq!(ids(&r), ["daily", "later"]);
        assert_eq!(r[0].vens, known());
    }

    /// GB-79: a persistent tariff from months ago is in force again (receivers count their 2000
    /// intervals from now), so a publish removes it; a repetition that ended by its own duration
    /// stays as history.
    #[test]
    fn replaced_events_remove_a_persistent_tariff_from_months_ago_and_skip_an_ended_one() {
        let events = vec![
            event(
                "old",
                "PRICE",
                "2026-09-01T00:00:00Z",
                24,
                Some("P9999Y"),
                &[],
            ),
            event(
                "week",
                "PRICE",
                "2026-09-01T00:00:00Z",
                24,
                Some("P7D"),
                &[],
            ),
        ];
        let r = replaced_events(
            &events,
            &tariff(),
            &[],
            &known(),
            &VenTargets::new(),
            t(NOW),
        );
        assert_eq!(ids(&r), ["old"]);
    }

    #[test]
    fn replaced_events_keep_an_event_that_also_reaches_vens_outside_the_choice() {
        let map: VenTargets = [
            (
                "ven-1".to_string(),
                vec!["ven-1".to_string(), "east".to_string()],
            ),
            (
                "ven-2".to_string(),
                vec!["ven-2".to_string(), "east".to_string()],
            ),
            ("ven-3".to_string(), vec!["ven-3".to_string()]),
        ]
        .into_iter()
        .collect();
        let events = vec![
            event("everyone", "PRICE", "2026-12-31T00:00:00Z", 24, None, &[]),
            event("east", "PRICE", "2026-12-31T00:00:00Z", 24, None, &["east"]),
            event("one", "PRICE", "2026-12-31T00:00:00Z", 24, None, &["ven-1"]),
            event(
                "nobody",
                "PRICE",
                "2026-12-31T00:00:00Z",
                24,
                None,
                &["ven-9"],
            ),
        ];
        let chosen = ["ven-1", "ven-2"].map(String::from).to_vec();
        let r = replaced_events(&events, &tariff(), &chosen, &known(), &map, t(NOW));
        assert_eq!(ids(&r), ["east", "one"]);
        assert_eq!(r[0].vens, chosen);
    }
}
