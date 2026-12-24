//! How far the summed fleet plan has been from the measured fleet power, by how far ahead the plan
//! was made (openspec `fleet-steering-page` D10).
//!
//! An hourly job stores, per VEN and finished hour, the plan's mean over that hour as it stood
//! `lead` hours before the hour began, next to the measured mean (1-minute rollups). The plan's
//! hour mean is the fleet plan's own (`fleet_plan::fleet_plan` over that one VEN, then
//! `steering_gap::planned_mean`), so this cannot add a plan up differently from the page. The
//! figures for a set of VENs are summed from these rows on request, over the hours every one of
//! them has both a plan and a measurement: a sum over fewer VENs is a different quantity.

use std::collections::BTreeMap;

use anyhow::Result;
use chrono::{DateTime, Duration, DurationRound, Utc};
use serde::Serialize;
use sqlx::PgPool;

use crate::fleet_plan::{fleet_plan, latest_plans_at};
use crate::steering_gap::planned_mean;

/// The lead-time bands: a plan made `from_hours` before the hour (inclusive) up to `to_hours`.
/// The plan read for a band is the one current `from_hours` before the hour began.
pub const LEAD_BANDS: [(i64, i64, &str); 4] = [
    (0, 1, "under 1 h"),
    (1, 6, "1–6 h"),
    (6, 24, "6–24 h"),
    (24, 48, "24–48 h"),
];

/// How long the stored comparisons are kept, and how far back a first run fills in.
pub const RETENTION_DAYS: i64 = 30;
const BACKFILL_DAYS: i64 = 7;
/// A band needs at least this many hours before it is reported as an error figure.
pub const MIN_HOURS: usize = 24;
/// An hour is measured only with at least this many 1-minute means behind it.
const MIN_MINUTES: i64 = 50;
/// The rollup trails the raw feed; an hour is finished this long after its end.
const SETTLE: Duration = Duration::minutes(5);

/// One stored comparison.
#[derive(Debug, Clone, PartialEq)]
pub struct AccuracyRow {
    pub ven_name: String,
    pub hour: DateTime<Utc>,
    pub lead_hours: i64,
    pub planned_kw: f64,
    pub measured_kw: f64,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct BandAccuracy {
    pub from_hours: i64,
    pub to_hours: i64,
    pub label: &'static str,
    /// Mean of |summed plan − summed measurement| over the qualifying hours, kW.
    pub mean_abs_error_kw: Option<f64>,
    /// Mean of (summed plan − summed measurement), kW: positive means the plan overstated import.
    pub bias_kw: Option<f64>,
    pub hours: usize,
    /// At least `MIN_HOURS` hours: otherwise the figures are absent, never zero.
    pub enough: bool,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PlanAccuracy {
    pub window_from: Option<DateTime<Utc>>,
    pub window_to: Option<DateTime<Utc>>,
    pub vens: usize,
    pub bands: Vec<BandAccuracy>,
}

/// The figures for `vens` (empty: every VEN that appears in `rows`).
pub fn accuracy(rows: &[AccuracyRow], vens: &[String]) -> PlanAccuracy {
    let chosen: Vec<String> = if vens.is_empty() {
        let mut all: Vec<String> = rows.iter().map(|r| r.ven_name.clone()).collect();
        all.sort();
        all.dedup();
        all
    } else {
        vens.to_vec()
    };
    let bands = LEAD_BANDS
        .iter()
        .map(|&(from_hours, to_hours, label)| {
            // hour -> (vens seen, summed plan, summed measurement)
            let mut by_hour: BTreeMap<DateTime<Utc>, (usize, f64, f64)> = BTreeMap::new();
            for r in rows
                .iter()
                .filter(|r| r.lead_hours == from_hours && chosen.contains(&r.ven_name))
            {
                let e = by_hour.entry(r.hour).or_default();
                e.0 += 1;
                e.1 += r.planned_kw;
                e.2 += r.measured_kw;
            }
            let errors: Vec<f64> = by_hour
                .values()
                .filter(|(n, _, _)| *n == chosen.len())
                .map(|(_, p, m)| p - m)
                .collect();
            let enough = !chosen.is_empty() && errors.len() >= MIN_HOURS;
            let mean = |f: fn(f64) -> f64| {
                enough.then(|| errors.iter().map(|e| f(*e)).sum::<f64>() / errors.len() as f64)
            };
            BandAccuracy {
                from_hours,
                to_hours,
                label,
                mean_abs_error_kw: mean(f64::abs),
                bias_kw: mean(|e| e),
                hours: errors.len(),
                enough,
            }
        })
        .collect();
    PlanAccuracy {
        window_from: rows.iter().map(|r| r.hour).min(),
        window_to: rows.iter().map(|r| r.hour + Duration::hours(1)).max(),
        vens: chosen.len(),
        bands,
    }
}

pub async fn init_schema(pool: &PgPool) -> Result<()> {
    sqlx::query(
        "CREATE TABLE IF NOT EXISTS lab_recorder.fleet_plan_accuracy (
            ven_name TEXT NOT NULL,
            hour TIMESTAMPTZ NOT NULL,
            lead_hours INT NOT NULL,
            planned_kw DOUBLE PRECISION NOT NULL,
            measured_kw DOUBLE PRECISION NOT NULL,
            PRIMARY KEY (ven_name, hour, lead_hours)
        )",
    )
    .execute(pool)
    .await?;
    Ok(())
}

/// The finished hours not yet stored, oldest first: after the newest stored hour (or from
/// `BACKFILL_DAYS` back), up to the last hour that ended `SETTLE` before `now`.
pub fn hours_to_refresh(
    newest_stored: Option<DateTime<Utc>>,
    now: DateTime<Utc>,
) -> Vec<DateTime<Utc>> {
    let hour = Duration::hours(1);
    let Ok(last_finished) = (now - SETTLE - hour).duration_trunc(hour) else {
        return vec![];
    };
    let floor = (now - Duration::days(BACKFILL_DAYS))
        .duration_trunc(hour)
        .unwrap_or(last_finished);
    let mut h = newest_stored.map_or(floor, |n| (n + hour).max(floor));
    let mut out = Vec::new();
    while h <= last_finished {
        out.push(h);
        h += hour;
    }
    out
}

/// Store the comparisons for every finished hour not yet stored, then drop what is past retention.
pub async fn refresh(pool: &PgPool, now: DateTime<Utc>) -> Result<usize> {
    let newest: Option<DateTime<Utc>> =
        sqlx::query_scalar("SELECT max(hour) FROM lab_recorder.fleet_plan_accuracy")
            .fetch_one(pool)
            .await?;
    let mut written = 0;
    for hour in hours_to_refresh(newest, now) {
        let end = hour + Duration::hours(1);
        let measured: Vec<(String, f64, i64)> = sqlx::query_as(
            "SELECT ven_name, avg(net_power_kw_mean), count(*)
             FROM lab_recorder.fleet_telemetry_1m
             WHERE bucket >= $1 AND bucket < $2 AND net_power_kw_mean IS NOT NULL
             GROUP BY ven_name",
        )
        .bind(hour)
        .bind(end)
        .fetch_all(pool)
        .await?;
        let measured: BTreeMap<String, f64> = measured
            .into_iter()
            .filter(|(_, _, n)| *n >= MIN_MINUTES)
            .map(|(v, kw, _)| (v, kw))
            .collect();
        for &(lead, _, _) in &LEAD_BANDS {
            let plans = latest_plans_at(pool, hour - Duration::hours(lead)).await?;
            for plan in &plans {
                let Some(&measured_kw) = measured.get(&plan.ven_name) else {
                    continue;
                };
                let one = fleet_plan(
                    std::slice::from_ref(plan),
                    std::slice::from_ref(&plan.ven_name),
                    hour,
                );
                let (Some(planned_kw), _, true) = planned_mean(&one, hour, end) else {
                    continue;
                };
                sqlx::query(
                    "INSERT INTO lab_recorder.fleet_plan_accuracy
                        (ven_name, hour, lead_hours, planned_kw, measured_kw)
                     VALUES ($1, $2, $3, $4, $5)
                     ON CONFLICT (ven_name, hour, lead_hours) DO NOTHING",
                )
                .bind(&plan.ven_name)
                .bind(hour)
                .bind(lead as i32)
                .bind(planned_kw)
                .bind(measured_kw)
                .execute(pool)
                .await?;
                written += 1;
            }
        }
    }
    sqlx::query("DELETE FROM lab_recorder.fleet_plan_accuracy WHERE hour < $1")
        .bind(now - Duration::days(RETENTION_DAYS))
        .execute(pool)
        .await?;
    Ok(written)
}

/// `refresh`, with its outcome logged: the retention loop's call, made after the rollup so the
/// hours it compares against are complete.
pub async fn refresh_logged(pool: &PgPool, now: DateTime<Utc>) {
    match refresh(pool, now).await {
        Ok(n) if n > 0 => tracing::info!(rows = n, "plan accuracy refreshed"),
        Ok(_) => {}
        Err(e) => tracing::warn!(error = %e, "plan accuracy refresh failed"),
    }
}

/// Every stored comparison, for `accuracy`.
pub async fn load(pool: &PgPool) -> Result<Vec<AccuracyRow>> {
    let rows: Vec<(String, DateTime<Utc>, i32, f64, f64)> = sqlx::query_as(
        "SELECT ven_name, hour, lead_hours, planned_kw, measured_kw
         FROM lab_recorder.fleet_plan_accuracy",
    )
    .fetch_all(pool)
    .await?;
    Ok(rows
        .into_iter()
        .map(
            |(ven_name, hour, lead, planned_kw, measured_kw)| AccuracyRow {
                ven_name,
                hour,
                lead_hours: lead as i64,
                planned_kw,
                measured_kw,
            },
        )
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn h(n: i64) -> DateTime<Utc> {
        DateTime::from_timestamp(1_766_570_400 + n * 3600, 0).unwrap()
    }

    fn row(ven: &str, hour: i64, lead: i64, planned: f64, measured: f64) -> AccuracyRow {
        AccuracyRow {
            ven_name: ven.into(),
            hour: h(hour),
            lead_hours: lead,
            planned_kw: planned,
            measured_kw: measured,
        }
    }

    /// 24 hours for two VENs whose summed error alternates +3 / −1 kW: MAE 2, bias +1.
    fn day(lead: i64) -> Vec<AccuracyRow> {
        (0..24)
            .flat_map(|i| {
                let err = if i % 2 == 0 { 3.0 } else { -1.0 };
                [
                    row("ven-2", i, lead, 10.0 + err, 10.0),
                    row("ven-3", i, lead, 5.0, 5.0),
                ]
            })
            .collect()
    }

    #[test]
    fn accuracy_sums_the_vens_then_takes_the_error_per_lead_band() {
        let a = accuracy(&day(1), &[]);
        let band = &a.bands[1];
        assert_eq!((band.from_hours, band.label), (1, "1–6 h"));
        assert_eq!(band.hours, 24);
        assert_eq!(band.mean_abs_error_kw, Some(2.0));
        assert_eq!(band.bias_kw, Some(1.0));
        assert_eq!(a.vens, 2);
        assert_eq!(a.window_from, Some(h(0)));
        assert_eq!(a.window_to, Some(h(24)));
    }

    #[test]
    fn accuracy_over_a_subset_sums_only_those_vens() {
        let a = accuracy(&day(1), &["ven-3".into()]);
        assert_eq!(a.bands[1].mean_abs_error_kw, Some(0.0));
        assert_eq!(a.vens, 1);
    }

    #[test]
    fn accuracy_counts_only_hours_every_chosen_ven_has() {
        let mut rows = day(0);
        rows.retain(|r| !(r.ven_name == "ven-3" && r.hour == h(5)));
        let a = accuracy(&rows, &["ven-2".into(), "ven-3".into()]);
        assert_eq!(a.bands[0].hours, 23);
        assert!(!a.bands[0].enough);
    }

    #[test]
    fn accuracy_with_too_little_history_reports_no_figure_rather_than_zero() {
        let a = accuracy(&day(0)[..10], &[]);
        assert_eq!(a.bands[0].mean_abs_error_kw, None);
        assert_eq!(a.bands[0].bias_kw, None);
        assert!(!a.bands[3].enough);
    }

    #[test]
    fn hours_to_refresh_continues_after_the_newest_stored_hour_up_to_the_last_finished_one() {
        let now = h(10) + Duration::minutes(20);
        assert_eq!(hours_to_refresh(Some(h(6)), now), vec![h(7), h(8), h(9)]);
        // 10:00–11:00 is not over; 09:00–10:00 ended 20 minutes ago, past the settle time.
        assert_eq!(
            hours_to_refresh(Some(h(9)), now),
            Vec::<DateTime<Utc>>::new()
        );
    }

    #[test]
    fn hours_to_refresh_backfills_a_week_on_a_first_run() {
        let now = h(200);
        let hours = hours_to_refresh(None, now);
        assert_eq!(hours.first(), Some(&h(200 - 24 * 7)));
        assert_eq!(hours.last(), Some(&h(198)));
    }
}
