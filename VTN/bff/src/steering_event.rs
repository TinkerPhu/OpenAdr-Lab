//! The advisor's events on the VTN: reading the hourly prices of its price event and the import
//! limits of its limit events, and writing new ones in place (openspec `fleet-steering-page` D6,
//! `fleet-cockpit-limits` D4).
//!
//! The events are published by the page (`toEventInput`, which writes their payload descriptors),
//! so this module never builds an event. It reads an event back, refuses it unless every value
//! declares its unit on the event itself in the lab's unit, and changes only payload values:
//! descriptors, timing, targets and priority go back exactly as the VTN returned them. Interval
//! timing is the receivers' own rule (`lab_core::event_timing::base_intervals`).

use chrono::{DateTime, Utc};
use lab_core::event_timing::{base_intervals, wire_name, OadrEvent};
use lab_core::wire_contract::{DeclaredBy, PayloadReader};
use serde_json::{json, Map, Value};

use crate::steering_advice::{HourPrices, SuggestedHour};

const IMPORT: &str = "PRICE";
const EXPORT: &str = "EXPORT_PRICE";
pub const IMPORT_LIMIT: &str = "IMPORT_CAPACITY_LIMIT";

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

/// One interval of an event the advisor writes: its bounds and the declared numbers it carries.
struct IntervalValues {
    start: DateTime<Utc>,
    end: DateTime<Utc>,
    values: Vec<(&'static str, f64)>,
}

/// The values of `types` per interval, in the lab's unit. Refused when one is not declared on the
/// event itself, or an interval has no derivable start or end.
fn declared_values(
    event: &Value,
    reader: &PayloadReader,
    types: &[&'static str],
) -> Result<Vec<IntervalValues>, String> {
    let parsed = parse(event)?;
    base_intervals(&parsed)
        .into_iter()
        .enumerate()
        .map(|(n, t)| {
            if !t.is_bounded() {
                return Err(format!("interval {n} has no start or no end"));
            }
            let mut values = Vec::new();
            for p in &t.interval.payloads {
                let wire = wire_name(&p.value_type);
                let Some(ty) = types.iter().find(|ty| **ty == wire) else {
                    continue;
                };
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
                values.push((*ty, value));
            }
            Ok(IntervalValues {
                start: t.start,
                end: t.end,
                values,
            })
        })
        .collect()
}

fn value_of(values: &[(&str, f64)], ty: &str) -> Option<f64> {
    values.iter().find(|(t, _)| *t == ty).map(|(_, v)| *v)
}

/// The event's prices per interval, in the lab's unit. Refused when a price is not declared on the
/// event itself, when an interval has no import price, or has no derivable start or end.
pub fn hour_prices(event: &Value, reader: &PayloadReader) -> Result<Vec<HourPrices>, String> {
    declared_values(event, reader, &[IMPORT, EXPORT])?
        .into_iter()
        .enumerate()
        .map(|(n, i)| {
            Ok(HourPrices {
                start: i.start,
                end: i.end,
                import_eur_per_kwh: value_of(&i.values, IMPORT)
                    .ok_or(format!("interval {n} has no import price"))?,
                export_eur_per_kwh: value_of(&i.values, EXPORT),
            })
        })
        .collect()
}

/// A limit event's import limit per interval start, in kW (`fleet-cockpit-limits` D4), refused like
/// the prices when a limit is not declared on the event or an interval has none.
pub fn hour_limits(
    event: &Value,
    reader: &PayloadReader,
) -> Result<Vec<(DateTime<Utc>, f64)>, String> {
    declared_values(event, reader, &[IMPORT_LIMIT])?
        .into_iter()
        .enumerate()
        .map(|(n, i)| {
            Ok((
                i.start,
                value_of(&i.values, IMPORT_LIMIT)
                    .ok_or(format!("interval {n} has no import limit"))?,
            ))
        })
        .collect()
}

/// An interval start and the payload values to write there, by payload type.
pub type IntervalChange<'a> = (DateTime<Utc>, Vec<(&'a str, f64)>);

/// The update body: the event as read, reduced to the request fields, with the named payloads of
/// the intervals starting at each given start replaced. Nothing else is written.
pub fn rewrite_payloads(event: &Value, changes: &[IntervalChange]) -> Result<Value, String> {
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
    for (start, values) in changes {
        let n = starts
            .iter()
            .position(|s| s == start)
            .ok_or(format!("no interval starts at {start}"))?;
        let payloads = intervals[n]
            .get_mut("payloads")
            .and_then(Value::as_array_mut)
            .ok_or(format!("interval {n} has no payloads"))?;
        for p in payloads.iter_mut() {
            let new = p
                .get("type")
                .and_then(Value::as_str)
                .and_then(|ty| value_of(values, ty));
            if let Some(v) = new {
                p["values"] = json!([v]);
            }
        }
    }
    Ok(Value::Object(body))
}

/// The prices of every changed hour replaced.
pub fn rewrite_values(event: &Value, changes: &[SuggestedHour]) -> Result<Value, String> {
    let changes: Vec<_> = changes
        .iter()
        .filter(|c| c.changed())
        .map(|c| {
            let mut values = vec![(IMPORT, c.to.import_eur_per_kwh)];
            values.extend(c.to.export_eur_per_kwh.map(|v| (EXPORT, v)));
            (c.start, values)
        })
        .collect();
    rewrite_payloads(event, &changes)
}

/// The import limit of each given hour replaced (kW).
pub fn rewrite_limits(event: &Value, limits: &[(DateTime<Utc>, f64)]) -> Result<Value, String> {
    let changes: Vec<_> = limits
        .iter()
        .map(|(start, kw)| (*start, vec![(IMPORT_LIMIT, *kw)]))
        .collect();
    rewrite_payloads(event, &changes)
}

#[cfg(test)]
mod tests {
    use super::*;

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

    fn limit_event(declare: bool) -> Value {
        let descriptors = if declare {
            json!([{"payloadType": "IMPORT_CAPACITY_LIMIT", "units": "KW"}])
        } else {
            Value::Null
        };
        json!({
            "id": "ev-limit-ven-4",
            "createdDateTime": "2026-12-24T08:00:00Z",
            "modificationDateTime": "2026-12-24T08:00:00Z",
            "objectType": "EVENT",
            "programID": "prog-1",
            "eventName": "steering limit ven-4",
            "targets": ["ven-4"],
            "payloadDescriptors": descriptors,
            "intervalPeriod": {"start": "2026-12-24T17:00:00Z"},
            "intervals": [
                {"id": 0, "intervalPeriod": {"start": "2026-12-24T17:00:00Z", "duration": "PT1H"},
                 "payloads": [{"type": "IMPORT_CAPACITY_LIMIT", "values": [25.0]}]},
                {"id": 1, "intervalPeriod": {"start": "2026-12-24T18:00:00Z", "duration": "PT1H"},
                 "payloads": [{"type": "IMPORT_CAPACITY_LIMIT", "values": [25.0]}]}
            ]
        })
    }

    #[test]
    fn hour_limits_reads_a_declared_limit_and_refuses_an_undeclared_one() {
        let limits = hour_limits(&limit_event(true), &PayloadReader::default()).unwrap();
        assert_eq!(
            limits,
            vec![
                (t("2026-12-24T17:00:00Z"), 25.0),
                (t("2026-12-24T18:00:00Z"), 25.0)
            ]
        );
        let err = hour_limits(&limit_event(false), &PayloadReader::default()).unwrap_err();
        assert!(
            err.contains("does not declare its unit on the event"),
            "{err}"
        );
    }

    #[test]
    fn rewrite_limits_changes_only_the_limit_of_the_given_hour() {
        let ev = limit_event(true);
        let body = rewrite_limits(&ev, &[(t("2026-12-24T18:00:00Z"), 3.4)]).unwrap();
        assert_eq!(body["intervals"][1]["payloads"][0]["values"], json!([3.4]));
        assert_eq!(body["intervals"][0], ev["intervals"][0]);
        assert_eq!(body["targets"], ev["targets"]);
    }
}
