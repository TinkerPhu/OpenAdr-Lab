//! The advisor's event on the VTN: reading its hourly prices and writing new ones in place
//! (openspec `fleet-steering-page` D6).
//!
//! The event is published by the page (`toEventInput`, which writes its payload descriptors), so
//! this module never builds an event. It reads the event back, refuses it unless every price
//! declares its unit on the event itself in the lab's unit, and changes only payload values:
//! descriptors, timing, targets and priority go back exactly as the VTN returned them. Interval
//! timing is the receivers' own rule (`lab_core::event_timing::base_intervals`).

use lab_core::event_timing::{base_intervals, wire_name, OadrEvent};
use lab_core::wire_contract::{DeclaredBy, PayloadReader};
use serde_json::{json, Map, Value};

use crate::steering_advice::{HourPrices, SuggestedHour};

const IMPORT: &str = "PRICE";
const EXPORT: &str = "EXPORT_PRICE";

/// The fields of an event the VTN takes back on `PUT /events/{id}` (`EventRequest`).
const REQUEST_FIELDS: [&str; 10] = [
    "objectType",
    "programID",
    "eventName",
    "duration",
    "priority",
    "targets",
    "reportDescriptors",
    "payloadDescriptors",
    "intervalPeriod",
    "intervals",
];

fn parse(event: &Value) -> Result<OadrEvent, String> {
    serde_json::from_value(event.clone())
        .map_err(|e| format!("not an event the advisor can read: {e}"))
}

/// The event's prices per interval, in the lab's unit. Refused when a price is not declared on the
/// event itself, when an interval has no import price, or has no derivable start or end.
pub fn hour_prices(event: &Value, reader: &PayloadReader) -> Result<Vec<HourPrices>, String> {
    let parsed = parse(event)?;
    base_intervals(&parsed)
        .into_iter()
        .enumerate()
        .map(|(n, t)| {
            if !t.is_bounded() {
                return Err(format!("interval {n} has no start or no end"));
            }
            let mut import = None;
            let mut export = None;
            for p in &t.interval.payloads {
                let ty = wire_name(&p.value_type);
                if ty != IMPORT && ty != EXPORT {
                    continue;
                }
                let value = match reader.read(&parsed, p) {
                    Some(Ok(r)) if r.declared_by == DeclaredBy::Event => r.value,
                    Some(Ok(_)) => {
                        return Err(format!(
                            "interval {n}: {ty} does not declare its unit on the event"
                        ))
                    }
                    Some(Err(refusal)) => {
                        return Err(format!("interval {n}: {ty} is refused: {refusal:?}"))
                    }
                    None => return Err(format!("interval {n}: {ty} carries no number")),
                };
                if ty == IMPORT {
                    import = Some(value);
                } else {
                    export = Some(value);
                }
            }
            Ok(HourPrices {
                start: t.start,
                end: t.end,
                import_eur_per_kwh: import.ok_or(format!("interval {n} has no import price"))?,
                export_eur_per_kwh: export,
            })
        })
        .collect()
}

/// The update body: the event as read, reduced to the request fields, with the prices of every
/// changed hour replaced. Nothing else is written.
pub fn rewrite_values(event: &Value, changes: &[SuggestedHour]) -> Result<Value, String> {
    let parsed = parse(event)?;
    let starts: Vec<_> = base_intervals(&parsed).iter().map(|t| t.start).collect();
    let mut body: Map<String, Value> = REQUEST_FIELDS
        .iter()
        .filter_map(|k| event.get(*k).map(|v| (k.to_string(), v.clone())))
        .collect();
    let intervals = body
        .get_mut("intervals")
        .and_then(Value::as_array_mut)
        .ok_or("the event has no intervals")?;
    for change in changes.iter().filter(|c| c.changed()) {
        let n = starts
            .iter()
            .position(|s| *s == change.start)
            .ok_or(format!("no interval starts at {}", change.start))?;
        let payloads = intervals[n]
            .get_mut("payloads")
            .and_then(Value::as_array_mut)
            .ok_or(format!("interval {n} has no payloads"))?;
        for p in payloads.iter_mut() {
            let new = match p.get("type").and_then(Value::as_str) {
                Some(IMPORT) => Some(change.to.import_eur_per_kwh),
                Some(EXPORT) => change.to.export_eur_per_kwh,
                _ => None,
            };
            if let Some(v) = new {
                p["values"] = json!([v]);
            }
        }
    }
    Ok(Value::Object(body))
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{DateTime, Utc};

    /// The event as the VTN returns one the page published: hourly, declared on the event.
    fn event(declare: bool) -> Value {
        let descriptors = if declare {
            json!([
                {"payloadType": "PRICE", "units": "KWH", "currency": "EUR"},
                {"payloadType": "EXPORT_PRICE", "units": "KWH", "currency": "EUR"}
            ])
        } else {
            Value::Null
        };
        json!({
            "id": "ev-steer",
            "createdDateTime": "2026-12-24T08:00:00Z",
            "modificationDateTime": "2026-12-24T08:00:00Z",
            "objectType": "EVENT",
            "programID": "prog-1",
            "eventName": "steering",
            "priority": 3,
            "targets": ["ven-4", "ven-5"],
            "payloadDescriptors": descriptors,
            "intervalPeriod": {"start": "2026-12-24T17:00:00Z"},
            "intervals": [
                {"id": 0, "intervalPeriod": {"start": "2026-12-24T17:00:00Z", "duration": "PT1H"},
                 "payloads": [{"type": "PRICE", "values": [0.30]}, {"type": "EXPORT_PRICE", "values": [0.08]}]},
                {"id": 1, "intervalPeriod": {"start": "2026-12-24T18:00:00Z", "duration": "PT1H"},
                 "payloads": [{"type": "PRICE", "values": [0.35]}, {"type": "EXPORT_PRICE", "values": [0.08]}]}
            ]
        })
    }

    fn t(s: &str) -> DateTime<Utc> {
        DateTime::parse_from_rfc3339(s).unwrap().with_timezone(&Utc)
    }

    #[test]
    fn hour_prices_reads_each_interval_in_the_lab_unit() {
        let prices = hour_prices(&event(true), &PayloadReader::default()).unwrap();
        assert_eq!(prices.len(), 2);
        assert_eq!(prices[1].start, t("2026-12-24T18:00:00Z"));
        assert_eq!(prices[1].end, t("2026-12-24T19:00:00Z"));
        assert_eq!(prices[1].import_eur_per_kwh, 0.35);
        assert_eq!(prices[1].export_eur_per_kwh, Some(0.08));
    }

    #[test]
    fn hour_prices_refuses_a_price_not_declared_on_the_event() {
        let err = hour_prices(&event(false), &PayloadReader::default()).unwrap_err();
        assert!(
            err.contains("does not declare its unit on the event"),
            "{err}"
        );
    }

    #[test]
    fn rewrite_values_changes_only_the_values_of_the_changed_hours() {
        let ev = event(true);
        let prices = hour_prices(&ev, &PayloadReader::default()).unwrap();
        let change = SuggestedHour {
            start: prices[1].start,
            end: prices[1].end,
            gap_kw: Some(8.0),
            gain: 0.005,
            from: prices[1].clone(),
            to: HourPrices {
                import_eur_per_kwh: 0.39,
                export_eur_per_kwh: Some(0.12),
                ..prices[1].clone()
            },
            limited: false,
        };
        let body = rewrite_values(&ev, &[change]).unwrap();
        assert_eq!(body["intervals"][1]["payloads"][0]["values"], json!([0.39]));
        assert_eq!(body["intervals"][1]["payloads"][1]["values"], json!([0.12]));
        assert_eq!(body["intervals"][0], ev["intervals"][0]);
        for k in [
            "payloadDescriptors",
            "intervalPeriod",
            "targets",
            "priority",
            "programID",
            "eventName",
            "objectType",
        ] {
            assert_eq!(body[k], ev[k], "{k} is written back unchanged");
        }
        // Server-held fields are not sent back.
        assert!(body.get("id").is_none());
        assert!(body.get("modificationDateTime").is_none());
    }
}
