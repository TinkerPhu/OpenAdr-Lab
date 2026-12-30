//! Reading back what the fleet published: the query half of the fleet's telemetry store.
//!
//! `fleet_store` writes every telemetry message into `lab_recorder.fleet_telemetry` and rolls it
//! up per minute; this module answers "what did the fleet do between `from` and `to`" from those
//! tables. It picks the table a window needs (`source_for`), resamples each VEN's series onto the
//! shared `lab-core` grid and sums the fleet with the count of VENs behind each total. It only
//! reads; schema, inserts and retention are `fleet_store`'s (split out for the file-size cap,
//! R-157).

use anyhow::Result;
use chrono::{DateTime, Duration, Utc};
use lab_core::time_series::{Aggregation, Interpolation, TimeSeries};
use serde_json::Value;
use sqlx::PgPool;

use crate::fleet_store::RAW_RETENTION_DAYS;

/// Past this age a query is served from the 1-minute rollup, because the raw
/// rows are gone. Deliberately shorter than the retention itself: a query that
/// straddles the boundary should not silently lose its older half.
const RAW_QUERY_HORIZON_DAYS: i64 = RAW_RETENTION_DAYS - 1;

/// Which table answers a query starting at `from`.
///
/// Named rather than inlined because the answer is also part of the response:
/// a reader comparing a 5-second series against a 1-minute one should be told
/// which they are looking at, not left to infer it from the sample spacing.
pub fn source_for(from: DateTime<Utc>, now: DateTime<Utc>) -> &'static str {
    if from >= now - Duration::days(RAW_QUERY_HORIZON_DAYS) {
        "raw"
    } else {
        "rollup"
    }
}

/// Which table answers a power series: the 1-minute rollup when the step is a minute or more
/// (a minute's mean is all such a bucket needs, and the rollup has a twelfth of the raw rows), or
/// when the raw rows are gone; the raw samples otherwise.
pub fn series_source(from: DateTime<Utc>, now: DateTime<Utc>, step: Duration) -> &'static str {
    if step >= Duration::minutes(1) {
        "rollup"
    } else {
        source_for(from, now)
    }
}

/// Per-VEN power series over a window, resampled onto a shared grid.
///
/// The grid comes from `lab-core`, which is also what the VEN plans on: two
/// services answering "what is this series at 12:05" with different arithmetic
/// is the divergence the shared crate exists to prevent (D-06).
///
/// From the rollup, the minutes the retention pass has not rolled up yet (its newest bucket
/// onward, which may itself be incomplete) are read from the raw samples, so the series reaches
/// up to now. Both reads go through time indexes (`fleet_telemetry_ts_idx`,
/// `fleet_telemetry_1m_bucket_idx`); the primary keys lead with the VEN and cannot serve them.
pub async fn power_series(
    pool: &PgPool,
    from: DateTime<Utc>,
    to: DateTime<Utc>,
    step: Duration,
    now: DateTime<Utc>,
) -> Result<(&'static str, Vec<(String, TimeSeries)>)> {
    let source = series_source(from, now, step);
    // Rollup buckets before `cut`, raw samples from it on. Raw only: `cut` is `from`. The cut is
    // read first and bound as a value: inside the query the planner cannot use the time index
    // for a bound it does not know, and scans the whole raw table (16 s on Node1 for 24 h).
    let cut: DateTime<Utc> = if source == "raw" {
        from
    } else {
        sqlx::query_scalar::<_, Option<DateTime<Utc>>>(
            "SELECT max(bucket) FROM lab_recorder.fleet_telemetry_1m
             WHERE bucket >= $1 AND bucket < $2",
        )
        .bind(from)
        .bind(to)
        .fetch_one(pool)
        .await?
        .unwrap_or(from)
    };
    let rows: Vec<(String, DateTime<Utc>, Option<f64>)> = sqlx::query_as(
        "SELECT ven_name, bucket AS ts, net_power_kw_mean
         FROM lab_recorder.fleet_telemetry_1m
         WHERE bucket >= $1 AND bucket < $2
         UNION ALL
         SELECT ven_name, ts, net_power_kw
         FROM lab_recorder.fleet_telemetry
         WHERE ts >= $2 AND ts < $3
         ORDER BY 1, 2",
    )
    .bind(from)
    .bind(cut)
    .bind(to)
    .fetch_all(pool)
    .await?;

    Ok((source, group_and_resample(rows, step)))
}

/// One row per VEN and minute (the last sample in that minute) with the snapshot's per-asset
/// object, for the service-level report. Only the raw table carries the payload, so a window
/// that needs the rollup answers `None`: the report is "unavailable" there, never zero. Only the
/// two declared figures leave the database: an asset's other values are not this report's business,
/// and one of them (a PV setpoint of `f64::MAX`, "no limit") is a number `serde_json` cannot read.
pub async fn asset_samples(
    pool: &PgPool,
    from: DateTime<Utc>,
    to: DateTime<Utc>,
    now: DateTime<Utc>,
) -> Result<Option<Vec<(String, DateTime<Utc>, Option<Value>)>>> {
    if source_for(from, now) != "raw" {
        return Ok(None);
    }
    let rows = sqlx::query_as(
        "SELECT DISTINCT ON (ven_name, date_trunc('minute', ts))
                ven_name, date_trunc('minute', ts), 
                (SELECT jsonb_object_agg(a.key, jsonb_build_object(
                            'unserved_energy_kwh', a.value -> 'unserved_energy_kwh',
                            'stored_energy_kwh', a.value -> 'stored_energy_kwh'))
                   FROM jsonb_each(payload_json -> 'assets') a)
         FROM lab_recorder.fleet_telemetry
         WHERE ts >= $1 AND ts < $2
         ORDER BY ven_name, date_trunc('minute', ts), ts DESC",
    )
    .bind(from)
    .bind(to)
    .fetch_all(pool)
    .await?;
    Ok(Some(rows))
}

/// Turn ordered `(ven, ts, value)` rows into one resampled series per VEN.
///
/// Separate from the query so the shaping is testable without a database —
/// the part that can be wrong in a way SQL cannot catch.
fn group_and_resample(
    rows: Vec<(String, DateTime<Utc>, Option<f64>)>,
    step: Duration,
) -> Vec<(String, TimeSeries)> {
    let mut out: Vec<(String, TimeSeries)> = Vec::new();
    for (ven, ts, value) in rows {
        // A row whose power is null is a message we stored but could not read
        // a meter value out of. It says the VEN was alive, not what it drew,
        // so it must not enter the series as a number.
        let Some(v) = value else { continue };
        match out.last_mut() {
            Some((name, series)) if *name == ven => series.samples.push((ts, v)),
            _ => out.push((
                ven,
                TimeSeries {
                    samples: vec![(ts, v)],
                    // Step, not Linear: a meter reading holds until the next
                    // one arrives. Interpolating between two samples would
                    // invent a ramp the site never had.
                    interpolation: Interpolation::Step,
                },
            )),
        }
    }
    for (_, series) in out.iter_mut() {
        *series = series.resample_uniform(step, Aggregation::Mean);
    }
    out
}

/// The fleet total at each grid timestamp, and how many VENs it is built from.
///
/// The count travels with the sum for the same reason the live route carries
/// `contributingVens`: a total over eleven VENs and a total over twenty look
/// identical once they are a number, and a fleet whose members drop in and out
/// of a window would otherwise show that as a change in demand.
///
/// VENs are summed only where they have a sample. A VEN absent from a bucket
/// is absent, not zero.
pub fn sum_over_grid(series: &[(String, TimeSeries)]) -> Vec<(DateTime<Utc>, f64, usize)> {
    let mut totals: std::collections::BTreeMap<DateTime<Utc>, (f64, usize)> = Default::default();
    for (_, s) in series {
        for (ts, v) in &s.samples {
            let entry = totals.entry(*ts).or_insert((0.0, 0));
            entry.0 += v;
            entry.1 += 1;
        }
    }
    totals
        .into_iter()
        .map(|(ts, (sum, n))| (ts, sum, n))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(s: &str) -> DateTime<Utc> {
        DateTime::parse_from_rfc3339(s).unwrap().with_timezone(&Utc)
    }

    #[test]
    fn series_source_takes_the_rollup_for_minute_steps_and_raw_below() {
        let now = t("2026-09-22T10:00:00Z");
        let day_ago = now - Duration::hours(24);
        assert_eq!(series_source(day_ago, now, Duration::minutes(1)), "rollup");
        assert_eq!(series_source(day_ago, now, Duration::minutes(15)), "rollup");
        assert_eq!(series_source(day_ago, now, Duration::seconds(5)), "raw");
        assert_eq!(
            series_source(now - Duration::days(30), now, Duration::seconds(5)),
            "rollup"
        );
    }

    #[test]
    fn source_is_the_rollup_only_once_the_raw_rows_are_gone() {
        let now = t("2026-09-22T10:00:00Z");
        assert_eq!(source_for(now - Duration::hours(2), now), "raw");
        assert_eq!(source_for(now - Duration::days(5), now), "raw");
        assert_eq!(source_for(now - Duration::days(30), now), "rollup");
    }

    #[test]
    fn group_and_resample_splits_by_ven_and_lands_on_a_shared_grid() {
        let rows = vec![
            ("ven-1".into(), t("2026-09-22T10:00:00Z"), Some(1000.0)),
            ("ven-1".into(), t("2026-09-22T10:00:30Z"), Some(2000.0)),
            ("ven-1".into(), t("2026-09-22T10:01:00Z"), Some(2000.0)),
            ("ven-2".into(), t("2026-09-22T10:00:00Z"), Some(-500.0)),
            ("ven-2".into(), t("2026-09-22T10:01:00Z"), Some(-500.0)),
        ];
        let out = group_and_resample(rows, Duration::minutes(1));
        assert_eq!(out.len(), 2);
        assert_eq!(out[0].0, "ven-1");
        assert_eq!(out[1].0, "ven-2");
        // Both VENs land on the same timestamps, which is what makes a fleet
        // sum addable rather than approximate.
        let g1: Vec<_> = out[0].1.samples.iter().map(|(ts, _)| *ts).collect();
        let g2: Vec<_> = out[1].1.samples.iter().map(|(ts, _)| *ts).collect();
        assert_eq!(g1, g2);
        assert!(!g1.is_empty());
    }

    /// Export stays negative through the store and the resampling, the same
    /// invariant F-3 fixed on the report side.
    #[test]
    fn group_and_resample_keeps_exported_power_negative() {
        let rows = vec![
            ("ven-1".into(), t("2026-09-22T10:00:00Z"), Some(-3000.0)),
            ("ven-1".into(), t("2026-09-22T10:01:00Z"), Some(-3000.0)),
            ("ven-1".into(), t("2026-09-22T10:02:00Z"), Some(-3000.0)),
        ];
        let out = group_and_resample(rows, Duration::minutes(1));
        assert!(out[0].1.samples.iter().all(|(_, v)| *v == -3000.0));
    }

    #[test]
    fn sum_over_grid_adds_import_and_export_with_their_signs() {
        let series = vec![
            (
                "ven-1".to_string(),
                TimeSeries {
                    samples: vec![(t("2026-09-22T10:00:00Z"), 4000.0)],
                    interpolation: Interpolation::Step,
                },
            ),
            (
                "ven-2".to_string(),
                TimeSeries {
                    samples: vec![(t("2026-09-22T10:00:00Z"), -1500.0)],
                    interpolation: Interpolation::Step,
                },
            ),
        ];
        assert_eq!(
            sum_over_grid(&series),
            vec![(t("2026-09-22T10:00:00Z"), 2500.0, 2)]
        );
    }

    /// A VEN with no sample in a bucket is absent from it, and the count says
    /// so -- otherwise a fleet losing members mid-window reads as falling
    /// demand.
    #[test]
    fn sum_over_grid_counts_only_the_vens_present_in_each_bucket() {
        let series = vec![
            (
                "ven-1".to_string(),
                TimeSeries {
                    samples: vec![
                        (t("2026-09-22T10:00:00Z"), 1000.0),
                        (t("2026-09-22T10:01:00Z"), 1000.0),
                    ],
                    interpolation: Interpolation::Step,
                },
            ),
            (
                "ven-2".to_string(),
                TimeSeries {
                    samples: vec![(t("2026-09-22T10:00:00Z"), 1000.0)],
                    interpolation: Interpolation::Step,
                },
            ),
        ];
        assert_eq!(
            sum_over_grid(&series),
            vec![
                (t("2026-09-22T10:00:00Z"), 2000.0, 2),
                (t("2026-09-22T10:01:00Z"), 1000.0, 1),
            ]
        );
    }

    /// A stored message we could not read a meter out of says the VEN was
    /// alive, not what it drew. Zero would be a different claim.
    #[test]
    fn group_and_resample_drops_rows_with_no_reading_rather_than_reading_them_as_zero() {
        let rows = vec![
            ("ven-1".into(), t("2026-09-22T10:00:00Z"), Some(1000.0)),
            ("ven-1".into(), t("2026-09-22T10:00:30Z"), None),
            ("ven-1".into(), t("2026-09-22T10:01:00Z"), Some(1000.0)),
        ];
        let out = group_and_resample(rows, Duration::minutes(1));
        assert!(out[0].1.samples.iter().all(|(_, v)| *v == 1000.0));
    }
}
