//! Phase 1 (A-1) — SQLite-backed `HistoryPort` adapter (infra ring).
//!
//! One file per VEN (`/data/history.sqlite`, docker volume so it survives
//! rebuilds). Schema versioned via `PRAGMA user_version` + an idempotent
//! migration run at `open()`. All access goes through a blocking
//! `std::sync::Mutex<Connection>` — rusqlite is blocking; callers in async
//! contexts must use `tokio::task::spawn_blocking`.
//!
//! Opened at boot by `boot/ports.rs`.

mod events;
mod forecast_accuracy;
mod notifications;
mod plan_history;
mod reports;
mod schema;
mod settings;
mod ticks;

use std::sync::Mutex;

use chrono::{DateTime, TimeZone, Utc};
use rusqlite::{params, Connection};

use crate::controller::HistoryPort;
use crate::entities::history::{
    EventReceived, ForecastAccuracySample, ForecastLeadKind, GridSample, HistoryPage, LedgerPeriod,
    PlanHistorySample, ReportSent, TickSample,
};
use crate::entities::DomainError;
use schema::{
    SCHEMA_V1, SCHEMA_V10, SCHEMA_V11, SCHEMA_V12, SCHEMA_V13, SCHEMA_V2, SCHEMA_V3, SCHEMA_V4,
    SCHEMA_V5, SCHEMA_V6, SCHEMA_V7, SCHEMA_V8, SCHEMA_V9, SCHEMA_VERSION,
};

type GridSampleRow = (
    i64,
    f64,
    f64,
    Option<f64>,
    Option<f64>,
    Option<f64>,
    Option<f64>,
    Option<f64>,
    Option<f64>,
    Option<f64>,
);

pub struct SqliteHistoryStore {
    conn: Mutex<Connection>,
}

/// Every row `sql` returns for `params`, each read column by column into the tuple `R`; `label`
/// names the query in the storage error. The one way the store reads rows, so every query fails
/// the same way.
fn query_rows<R>(
    conn: &Connection,
    sql: &str,
    params: impl rusqlite::Params,
    label: &str,
) -> Result<Vec<R>, DomainError>
where
    R: for<'a> TryFrom<&'a rusqlite::Row<'a>, Error = rusqlite::Error>,
{
    let mut stmt = conn
        .prepare(sql)
        .map_err(|e| DomainError::StorageError(format!("prepare {label}: {e}")))?;
    let rows: Result<Vec<R>, _> = stmt
        .query_map(params, |row| R::try_from(row))
        .map_err(|e| DomainError::StorageError(format!("{label}: {e}")))?
        .collect();
    rows.map_err(|e| DomainError::StorageError(format!("read {label} rows: {e}")))
}

fn to_unix(ts: DateTime<Utc>) -> i64 {
    ts.timestamp()
}

fn from_unix(secs: i64) -> Result<DateTime<Utc>, DomainError> {
    Utc.timestamp_opt(secs, 0)
        .single()
        .ok_or_else(|| DomainError::StorageError(format!("invalid stored timestamp: {secs}")))
}

impl SqliteHistoryStore {
    /// Open (creating if absent) the history database at `path` and run any
    /// pending migration. Idempotent — safe to call against an already
    /// up-to-date database.
    pub fn open(path: &str) -> Result<Self, DomainError> {
        let conn = Connection::open(path)
            .map_err(|e| DomainError::StorageError(format!("open {path}: {e}")))?;
        Self::from_connection(conn)
    }

    fn from_connection(conn: Connection) -> Result<Self, DomainError> {
        conn.pragma_update(None, "journal_mode", "WAL")
            .map_err(|e| DomainError::StorageError(format!("set WAL mode: {e}")))?;
        Self::migrate(&conn)?;
        Ok(Self {
            conn: Mutex::new(conn),
        })
    }

    fn migrate(conn: &Connection) -> Result<(), DomainError> {
        let version: i64 = conn
            .query_row("PRAGMA user_version", [], |row| row.get(0))
            .map_err(|e| DomainError::StorageError(format!("read user_version: {e}")))?;
        if version >= SCHEMA_VERSION {
            return Ok(());
        }
        if version < 1 {
            conn.execute_batch(SCHEMA_V1)
                .map_err(|e| DomainError::StorageError(format!("apply schema v1: {e}")))?;
        }
        if version < 2 {
            conn.execute_batch(SCHEMA_V2)
                .map_err(|e| DomainError::StorageError(format!("apply schema v2: {e}")))?;
        }
        if version < 3 {
            conn.execute_batch(SCHEMA_V3)
                .map_err(|e| DomainError::StorageError(format!("apply schema v3: {e}")))?;
        }
        if version < 4 {
            conn.execute_batch(SCHEMA_V4)
                .map_err(|e| DomainError::StorageError(format!("apply schema v4: {e}")))?;
        }
        if version < 5 {
            conn.execute_batch(SCHEMA_V5)
                .map_err(|e| DomainError::StorageError(format!("apply schema v5: {e}")))?;
        }
        if version < 6 {
            conn.execute_batch(SCHEMA_V6)
                .map_err(|e| DomainError::StorageError(format!("apply schema v6: {e}")))?;
        }
        if version < 7 {
            conn.execute_batch(SCHEMA_V7)
                .map_err(|e| DomainError::StorageError(format!("apply schema v7: {e}")))?;
        }
        if version < 8 {
            conn.execute_batch(SCHEMA_V8)
                .map_err(|e| DomainError::StorageError(format!("apply schema v8: {e}")))?;
        }
        if version < 9 {
            conn.execute_batch(SCHEMA_V9)
                .map_err(|e| DomainError::StorageError(format!("apply schema v9: {e}")))?;
        }
        if version < 10 {
            conn.execute_batch(SCHEMA_V10)
                .map_err(|e| DomainError::StorageError(format!("apply schema v10: {e}")))?;
        }
        if version < 11 {
            conn.execute_batch(SCHEMA_V11)
                .map_err(|e| DomainError::StorageError(format!("apply schema v11: {e}")))?;
        }
        if version < 12 {
            conn.execute_batch(SCHEMA_V12)
                .map_err(|e| DomainError::StorageError(format!("apply schema v12: {e}")))?;
        }
        if version < 13 {
            conn.execute_batch(SCHEMA_V13)
                .map_err(|e| DomainError::StorageError(format!("apply schema v13: {e}")))?;
        }
        conn.pragma_update(None, "user_version", SCHEMA_VERSION)
            .map_err(|e| DomainError::StorageError(format!("set user_version: {e}")))?;
        Ok(())
    }

    fn lock(&self) -> Result<std::sync::MutexGuard<'_, Connection>, DomainError> {
        self.conn
            .lock()
            .map_err(|_| DomainError::StorageError("history db connection poisoned".into()))
    }
}

impl HistoryPort for SqliteHistoryStore {
    fn append_tick_samples(&self, rows: &[TickSample]) -> Result<(), DomainError> {
        let mut conn = self.lock()?;
        ticks::append(&mut conn, rows)
    }

    fn append_grid_sample(&self, row: &GridSample) -> Result<(), DomainError> {
        let conn = self.lock()?;
        conn.execute(
            "INSERT INTO grid_samples
                (ts, import_kw, export_kw, import_tariff_eur_kwh, export_tariff_eur_kwh, co2_g_kwh,
                 import_limit_kw, export_limit_kw, up_kw, down_kw)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![
                to_unix(row.ts),
                row.import_kw,
                row.export_kw,
                row.import_tariff_eur_kwh,
                row.export_tariff_eur_kwh,
                row.co2_g_kwh,
                row.import_limit_kw,
                row.export_limit_kw,
                row.up_kw,
                row.down_kw,
            ],
        )
        .map_err(|e| DomainError::StorageError(format!("insert grid sample: {e}")))?;
        Ok(())
    }

    fn append_event_received(&self, row: &EventReceived) -> Result<(), DomainError> {
        let conn = self.lock()?;
        conn.execute(
            "INSERT INTO events_received (received_at, event_id, event_type, payload_json)
             VALUES (?1, ?2, ?3, ?4)",
            params![
                to_unix(row.received_at),
                row.event_id,
                row.event_type,
                row.payload_json,
            ],
        )
        .map_err(|e| DomainError::StorageError(format!("insert event received: {e}")))?;
        Ok(())
    }

    fn append_report_sent(&self, row: &ReportSent) -> Result<(), DomainError> {
        let conn = self.lock()?;
        conn.execute(
            "INSERT INTO reports_sent (sent_at, report_type, event_id, payload_json)
             VALUES (?1, ?2, ?3, ?4)",
            params![
                to_unix(row.sent_at),
                row.report_type,
                row.event_id,
                row.payload_json,
            ],
        )
        .map_err(|e| DomainError::StorageError(format!("insert report sent: {e}")))?;
        Ok(())
    }

    fn append_ledger_period(&self, row: &LedgerPeriod) -> Result<(), DomainError> {
        let conn = self.lock()?;
        conn.execute(
            "INSERT INTO ledger_periods
                (asset_id, period_start, period_end, energy_kwh, cost_eur, co2_kg)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                row.asset_id,
                to_unix(row.period_start),
                to_unix(row.period_end),
                row.energy_kwh,
                row.cost_eur,
                row.co2_kg,
            ],
        )
        .map_err(|e| DomainError::StorageError(format!("insert ledger period: {e}")))?;
        Ok(())
    }

    fn query_ticks(
        &self,
        from: DateTime<Utc>,
        to: DateTime<Utc>,
        asset_id: Option<&str>,
    ) -> Result<Vec<TickSample>, DomainError> {
        let conn = self.lock()?;
        ticks::query(&conn, from, to, asset_id)
    }

    fn query_grid(
        &self,
        from: DateTime<Utc>,
        to: DateTime<Utc>,
    ) -> Result<Vec<GridSample>, DomainError> {
        let conn = self.lock()?;
        let raw: Vec<GridSampleRow> = query_rows(
            &conn,
            "SELECT ts, import_kw, export_kw, import_tariff_eur_kwh, export_tariff_eur_kwh, co2_g_kwh,
                    import_limit_kw, export_limit_kw, up_kw, down_kw
             FROM grid_samples WHERE ts >= ?1 AND ts < ?2 ORDER BY ts ASC",
            params![to_unix(from), to_unix(to)],
            "query_grid",
        )?;

        raw.into_iter()
            .map(
                |(
                    ts,
                    import_kw,
                    export_kw,
                    import_tariff_eur_kwh,
                    export_tariff_eur_kwh,
                    co2_g_kwh,
                    import_limit_kw,
                    export_limit_kw,
                    up_kw,
                    down_kw,
                )|
                 -> Result<GridSample, DomainError> {
                    Ok(GridSample {
                        ts: from_unix(ts)?,
                        import_kw,
                        export_kw,
                        import_tariff_eur_kwh,
                        export_tariff_eur_kwh,
                        co2_g_kwh,
                        import_limit_kw,
                        export_limit_kw,
                        up_kw,
                        down_kw,
                    })
                },
            )
            .collect()
    }

    fn query_events(
        &self,
        from: DateTime<Utc>,
        to: DateTime<Utc>,
        limit: u32,
        offset: u32,
    ) -> Result<HistoryPage<EventReceived>, DomainError> {
        let conn = self.lock()?;
        events::query(&conn, from, to, limit, offset)
    }

    fn query_reports(
        &self,
        from: DateTime<Utc>,
        to: DateTime<Utc>,
        limit: u32,
        offset: u32,
    ) -> Result<HistoryPage<ReportSent>, DomainError> {
        let conn = self.lock()?;
        reports::query(&conn, from, to, limit, offset)
    }

    fn query_ledger_periods(&self, asset_id: &str) -> Result<Vec<LedgerPeriod>, DomainError> {
        let conn = self.lock()?;
        let raw: Vec<(String, i64, i64, f64, f64, f64)> = query_rows(
            &conn,
            "SELECT asset_id, period_start, period_end, energy_kwh, cost_eur, co2_kg
             FROM ledger_periods WHERE asset_id = ?1 ORDER BY period_start ASC",
            params![asset_id],
            "query_ledger_periods",
        )?;

        raw.into_iter()
            .map(
                |(asset_id, period_start, period_end, energy_kwh, cost_eur, co2_kg)| -> Result<LedgerPeriod, DomainError> {
                    Ok(LedgerPeriod {
                        asset_id,
                        period_start: from_unix(period_start)?,
                        period_end: from_unix(period_end)?,
                        energy_kwh,
                        cost_eur,
                        co2_kg,
                    })
                },
            )
            .collect()
    }

    fn append_notification(
        &self,
        row: &crate::entities::notification::UserNotification,
    ) -> Result<(), DomainError> {
        notifications::append(&*self.lock()?, row)
    }

    fn query_notifications(
        &self,
        since: Option<DateTime<Utc>>,
        limit: usize,
        severity: Option<crate::entities::design_vocabulary::UserNotificationSeverity>,
    ) -> Result<Vec<crate::entities::notification::UserNotification>, DomainError> {
        notifications::query(&*self.lock()?, since, limit, severity)
    }

    fn update_notification_seen(
        &self,
        id: uuid::Uuid,
        count: u32,
        last_seen_at: DateTime<Utc>,
    ) -> Result<(), DomainError> {
        notifications::update_seen(&*self.lock()?, id, count, last_seen_at)
    }

    fn append_forecast_samples(&self, rows: &[ForecastAccuracySample]) -> Result<(), DomainError> {
        let mut conn = self.lock()?;
        forecast_accuracy::append(&mut conn, rows)
    }

    fn reconcile_forecast_actuals(
        &self,
        ticks: &[TickSample],
        window_s: i64,
    ) -> Result<(), DomainError> {
        let mut conn = self.lock()?;
        forecast_accuracy::reconcile(&mut conn, ticks, window_s)
    }

    fn query_forecast_accuracy(
        &self,
        from: DateTime<Utc>,
        to: DateTime<Utc>,
        asset_id: Option<&str>,
        lead_kind: Option<ForecastLeadKind>,
    ) -> Result<Vec<ForecastAccuracySample>, DomainError> {
        let conn = self.lock()?;
        forecast_accuracy::query(&conn, from, to, asset_id, lead_kind)
    }

    fn append_plan_history(&self, rows: &[PlanHistorySample]) -> Result<(), DomainError> {
        let mut conn = self.lock()?;
        plan_history::append(&mut conn, rows)
    }

    fn query_plan_history(
        &self,
        from: DateTime<Utc>,
        to: DateTime<Utc>,
    ) -> Result<Vec<PlanHistorySample>, DomainError> {
        let conn = self.lock()?;
        plan_history::query(&conn, from, to)
    }

    fn prune_before(&self, cutoff: DateTime<Utc>) -> Result<u64, DomainError> {
        let conn = self.lock()?;
        let cutoff_unix = to_unix(cutoff);
        let mut total: u64 = 0;
        for (table, col) in [
            ("tick_samples", "ts"),
            ("grid_samples", "ts"),
            ("events_received", "received_at"),
            ("reports_sent", "sent_at"),
            ("ledger_periods", "period_end"),
            ("notifications", "created_at"),
            ("forecast_accuracy_samples", "target_ts"),
            ("plan_history", "created_at"),
        ] {
            let sql = format!("DELETE FROM {table} WHERE {col} < ?1");
            let n = conn
                .execute(&sql, params![cutoff_unix])
                .map_err(|e| DomainError::StorageError(format!("prune {table}: {e}")))?;
            total += n as u64;
        }
        // WP1.3: reclaim WAL space after a bulk delete. PASSIVE mode never
        // blocks writers, so this is safe to run inline on every prune.
        conn.execute_batch("PRAGMA wal_checkpoint(PASSIVE);")
            .map_err(|e| DomainError::StorageError(format!("wal_checkpoint: {e}")))?;
        Ok(total)
    }
}

#[cfg(test)]
impl SqliteHistoryStore {
    /// In-memory database for tests — no filesystem I/O.
    pub fn in_memory() -> Result<Self, DomainError> {
        let conn = Connection::open_in_memory()
            .map_err(|e| DomainError::StorageError(format!("open in-memory db: {e}")))?;
        Self::from_connection(conn)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn query_rows_reads_each_row_into_a_tuple() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE t (a INTEGER, b TEXT); INSERT INTO t VALUES (1, 'x'), (2, 'y');",
        )
        .unwrap();
        let rows: Vec<(i64, String)> = query_rows(
            &conn,
            "SELECT a, b FROM t WHERE a >= ?1 ORDER BY a",
            params![1],
            "t",
        )
        .unwrap();
        assert_eq!(rows, [(1, "x".to_string()), (2, "y".to_string())]);
    }

    #[test]
    fn query_rows_names_the_query_in_the_storage_error() {
        let conn = Connection::open_in_memory().unwrap();
        let err = query_rows::<(i64,)>(&conn, "SELECT a FROM missing", params![], "query_missing")
            .unwrap_err();
        assert!(err.to_string().contains("prepare query_missing"), "{err}");
    }

    fn ts(secs_from_epoch: i64) -> DateTime<Utc> {
        Utc.timestamp_opt(secs_from_epoch, 0).unwrap()
    }

    #[test]
    fn test_migrate_creates_schema_and_sets_user_version() {
        let store = SqliteHistoryStore::in_memory().expect("open should succeed");
        let conn = store.conn.lock().unwrap();
        let version: i64 = conn
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .unwrap();
        assert_eq!(version, SCHEMA_VERSION);
        let table_count: i64 = conn
            .query_row(
                "SELECT count(*) FROM sqlite_master WHERE type='table'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(
            table_count, 9,
            "expected 5 tables from schema v1 (plan_snapshots dropped by v7, R-63) + \
             notifications (v2) + user_settings (v3) + forecast_accuracy_samples (v8) + \
             plan_history (v10, GB-25)"
        );
    }

    #[test]
    fn test_migration_idempotent_on_existing_db() {
        let store = SqliteHistoryStore::in_memory().expect("first open");
        // Re-run migration against the same already-migrated connection —
        // must not error or duplicate schema objects.
        let conn = store.conn.lock().unwrap();
        SqliteHistoryStore::migrate(&conn).expect("second migrate call must be a no-op");
    }

    #[test]
    fn test_append_tick_samples_roundtrip() {
        let store = SqliteHistoryStore::in_memory().unwrap();
        let rows = vec![
            TickSample {
                ts: ts(1000),
                asset_id: "ev".into(),
                power_kw: 3.5,
                soc_pct: Some(42.0),
                temperature_c: None,
                generation_limit_kw: None,
                curtailment_source: None,
                plugged: Some(0.5),
            },
            TickSample {
                ts: ts(1060),
                asset_id: "heater".into(),
                power_kw: 1.2,
                soc_pct: None,
                temperature_c: Some(55.0),
                generation_limit_kw: None,
                curtailment_source: None,
                plugged: None,
            },
        ];
        store.append_tick_samples(&rows).unwrap();

        let queried = store.query_ticks(ts(0), ts(2000), None).unwrap();
        assert_eq!(queried, rows);
    }

    #[test]
    fn test_query_ticks_filters_by_asset() {
        let store = SqliteHistoryStore::in_memory().unwrap();
        store
            .append_tick_samples(&[
                TickSample {
                    ts: ts(1000),
                    asset_id: "ev".into(),
                    power_kw: 3.5,
                    soc_pct: None,
                    temperature_c: None,
                    generation_limit_kw: None,
                    curtailment_source: None,
                    plugged: None,
                },
                TickSample {
                    ts: ts(1000),
                    asset_id: "heater".into(),
                    power_kw: 1.2,
                    soc_pct: None,
                    temperature_c: None,
                    generation_limit_kw: None,
                    curtailment_source: None,
                    plugged: None,
                },
            ])
            .unwrap();

        let ev_only = store.query_ticks(ts(0), ts(2000), Some("ev")).unwrap();
        assert_eq!(ev_only.len(), 1);
        assert_eq!(ev_only[0].asset_id, "ev");
    }

    #[test]
    fn test_append_and_query_grid_sample() {
        let store = SqliteHistoryStore::in_memory().unwrap();
        let row = GridSample {
            ts: ts(500),
            import_kw: 2.0,
            export_kw: 0.0,
            import_tariff_eur_kwh: Some(0.25),
            export_tariff_eur_kwh: Some(0.05),
            co2_g_kwh: Some(300.0),
            import_limit_kw: Some(5.0),
            export_limit_kw: Some(3.0),
            up_kw: Some(1.5),
            down_kw: Some(2.5),
        };
        store.append_grid_sample(&row).unwrap();
        let rows = store.query_grid(ts(0), ts(1000)).unwrap();
        assert_eq!(rows, vec![row]);
    }

    #[test]
    fn test_append_and_query_grid_sample_no_capacity_limit_stores_null_not_zero() {
        let store = SqliteHistoryStore::in_memory().unwrap();
        let row = GridSample {
            ts: ts(500),
            import_kw: 2.0,
            export_kw: 0.0,
            import_tariff_eur_kwh: Some(0.25),
            export_tariff_eur_kwh: Some(0.05),
            co2_g_kwh: Some(300.0),
            import_limit_kw: None,
            export_limit_kw: None,
            up_kw: None,
            down_kw: None,
        };
        store.append_grid_sample(&row).unwrap();
        let rows = store.query_grid(ts(0), ts(1000)).unwrap();
        assert_eq!(rows[0].import_limit_kw, None);
        assert_eq!(rows[0].export_limit_kw, None);
    }

    #[test]
    fn test_append_and_query_event_received() {
        let store = SqliteHistoryStore::in_memory().unwrap();
        let row = EventReceived {
            received_at: ts(200),
            event_id: "evt-1".into(),
            event_type: "PRICE".into(),
            payload_json: "{}".into(),
        };
        store.append_event_received(&row).unwrap();
        let page = store.query_events(ts(0), ts(1000), 100, 0).unwrap();
        assert_eq!(page.rows, vec![row]);
        assert_eq!(page.total, 1);
    }

    #[test]
    fn test_append_and_query_report_sent() {
        let store = SqliteHistoryStore::in_memory().unwrap();
        let row = ReportSent {
            sent_at: ts(300),
            report_type: "USAGE".into(),
            event_id: "evt-1".into(),
            payload_json: "{}".into(),
        };
        store.append_report_sent(&row).unwrap();
        let page = store.query_reports(ts(0), ts(1000), 100, 0).unwrap();
        assert_eq!(page.rows, vec![row]);
        assert_eq!(page.total, 1);
    }

    #[test]
    fn test_append_and_query_ledger_period() {
        let store = SqliteHistoryStore::in_memory().unwrap();
        let row = LedgerPeriod {
            asset_id: "battery".into(),
            period_start: ts(0),
            period_end: ts(30 * 24 * 3600),
            energy_kwh: 120.5,
            cost_eur: 24.1,
            co2_kg: 15.0,
        };
        store.append_ledger_period(&row).unwrap();
        let rows = store.query_ledger_periods("battery").unwrap();
        assert_eq!(rows, vec![row]);
    }

    #[test]
    fn test_prune_before_deletes_only_older() {
        let store = SqliteHistoryStore::in_memory().unwrap();
        store
            .append_tick_samples(&[
                TickSample {
                    ts: ts(100),
                    asset_id: "ev".into(),
                    power_kw: 1.0,
                    soc_pct: None,
                    temperature_c: None,
                    generation_limit_kw: None,
                    curtailment_source: None,
                    plugged: None,
                },
                TickSample {
                    ts: ts(10_000),
                    asset_id: "ev".into(),
                    power_kw: 2.0,
                    soc_pct: None,
                    temperature_c: None,
                    generation_limit_kw: None,
                    curtailment_source: None,
                    plugged: None,
                },
            ])
            .unwrap();
        store
            .append_grid_sample(&GridSample {
                ts: ts(100),
                import_kw: 1.0,
                export_kw: 0.0,
                import_tariff_eur_kwh: None,
                export_tariff_eur_kwh: None,
                co2_g_kwh: None,
                import_limit_kw: None,
                export_limit_kw: None,
                up_kw: None,
                down_kw: None,
            })
            .unwrap();

        let deleted = store.prune_before(ts(5000)).unwrap();
        assert_eq!(
            deleted, 2,
            "one old tick_sample row + one old grid_sample row"
        );

        let remaining = store.query_ticks(ts(0), ts(20_000), None).unwrap();
        assert_eq!(remaining.len(), 1);
        assert_eq!(remaining[0].ts, ts(10_000));
    }

    #[test]
    fn test_prune_before_no_matches_returns_zero() {
        let store = SqliteHistoryStore::in_memory().unwrap();
        store
            .append_tick_samples(&[TickSample {
                ts: ts(10_000),
                asset_id: "ev".into(),
                power_kw: 1.0,
                soc_pct: None,
                temperature_c: None,
                generation_limit_kw: None,
                curtailment_source: None,
                plugged: None,
            }])
            .unwrap();
        let deleted = store.prune_before(ts(100)).unwrap();
        assert_eq!(deleted, 0);
    }

    // ── forecast_accuracy_samples (forecast-accuracy-tracking, task 2.6) ────

    fn forecast_sample(asset_id: &str, target_ts: DateTime<Utc>) -> ForecastAccuracySample {
        ForecastAccuracySample {
            asset_id: asset_id.into(),
            lead_kind: ForecastLeadKind::Near,
            target_ts,
            predicted_kw: 1.5,
            predicted_at: ts(0),
            actual_kw: None,
            actual_at: None,
            model_version: None,
        }
    }

    #[test]
    fn test_forecast_sample_model_version_round_trips_and_older_rows_read_as_none() {
        let store = SqliteHistoryStore::in_memory().unwrap();
        store
            .append_forecast_samples(&[
                ForecastAccuracySample {
                    model_version: Some("pv-2026-12-27".into()),
                    ..forecast_sample("pv", ts(100))
                },
                forecast_sample("pv", ts(200)),
            ])
            .unwrap();
        let rows = store
            .query_forecast_accuracy(ts(0), ts(300), None, None)
            .unwrap();
        assert_eq!(rows[0].model_version.as_deref(), Some("pv-2026-12-27"));
        assert_eq!(rows[1].model_version, None);
    }

    #[test]
    fn test_append_and_query_forecast_samples_roundtrip() {
        let store = SqliteHistoryStore::in_memory().unwrap();
        let row = forecast_sample("pv", ts(100));
        store
            .append_forecast_samples(std::slice::from_ref(&row))
            .unwrap();
        let rows = store
            .query_forecast_accuracy(ts(0), ts(200), None, None)
            .unwrap();
        assert_eq!(rows, vec![row]);
    }

    #[test]
    fn test_reconcile_forecast_actuals_fills_matching_open_row() {
        let store = SqliteHistoryStore::in_memory().unwrap();
        store
            .append_forecast_samples(&[forecast_sample("pv", ts(100))])
            .unwrap();
        store
            .reconcile_forecast_actuals(
                &[TickSample {
                    ts: ts(100),
                    asset_id: "pv".into(),
                    power_kw: 2.5,
                    soc_pct: None,
                    temperature_c: None,
                    generation_limit_kw: None,
                    curtailment_source: None,
                    plugged: None,
                }],
                60,
            )
            .unwrap();
        let rows = store
            .query_forecast_accuracy(ts(0), ts(200), None, None)
            .unwrap();
        assert_eq!(rows[0].actual_kw, Some(2.5));
        assert_eq!(rows[0].actual_at, Some(ts(100)));
    }

    #[test]
    fn test_reconcile_forecast_actuals_leaves_non_matching_row_untouched() {
        let store = SqliteHistoryStore::in_memory().unwrap();
        store
            .append_forecast_samples(&[forecast_sample("pv", ts(1_000_000))])
            .unwrap();
        store
            .reconcile_forecast_actuals(
                &[TickSample {
                    ts: ts(100),
                    asset_id: "pv".into(),
                    power_kw: 2.5,
                    soc_pct: None,
                    temperature_c: None,
                    generation_limit_kw: None,
                    curtailment_source: None,
                    plugged: None,
                }],
                60,
            )
            .unwrap();
        let rows = store
            .query_forecast_accuracy(ts(0), ts(2_000_000), None, None)
            .unwrap();
        assert_eq!(rows[0].actual_kw, None);
    }

    #[test]
    fn test_reconcile_forecast_actuals_does_not_overwrite_an_already_reconciled_row() {
        let store = SqliteHistoryStore::in_memory().unwrap();
        store
            .append_forecast_samples(&[forecast_sample("pv", ts(100))])
            .unwrap();
        let tick = TickSample {
            ts: ts(100),
            asset_id: "pv".into(),
            power_kw: 2.5,
            soc_pct: None,
            temperature_c: None,
            generation_limit_kw: None,
            curtailment_source: None,
            plugged: None,
        };
        store
            .reconcile_forecast_actuals(std::slice::from_ref(&tick), 60)
            .unwrap();
        let second_tick = TickSample {
            power_kw: 9.9,
            ..tick
        };
        store
            .reconcile_forecast_actuals(&[second_tick], 60)
            .unwrap();
        let rows = store
            .query_forecast_accuracy(ts(0), ts(200), None, None)
            .unwrap();
        assert_eq!(
            rows[0].actual_kw,
            Some(2.5),
            "first reconciliation must stick"
        );
    }

    #[test]
    fn test_prune_before_deletes_forecast_samples_by_target_ts_regardless_of_reconciliation() {
        let store = SqliteHistoryStore::in_memory().unwrap();
        store
            .append_forecast_samples(&[
                forecast_sample("pv", ts(1)),        // unreconciled, old
                forecast_sample("base_load", ts(2)), // will be reconciled, old
            ])
            .unwrap();
        store
            .reconcile_forecast_actuals(
                &[TickSample {
                    ts: ts(2),
                    asset_id: "base_load".into(),
                    power_kw: 3.0,
                    soc_pct: None,
                    temperature_c: None,
                    generation_limit_kw: None,
                    curtailment_source: None,
                    plugged: None,
                }],
                60,
            )
            .unwrap();

        let deleted = store.prune_before(ts(1000)).unwrap();
        assert_eq!(
            deleted, 2,
            "both rows pruned regardless of reconciliation state"
        );
        assert!(store
            .query_forecast_accuracy(ts(0), ts(2000), None, None)
            .unwrap()
            .is_empty());
    }

    #[test]
    fn test_query_forecast_accuracy_filters_by_lead_kind() {
        let store = SqliteHistoryStore::in_memory().unwrap();
        store
            .append_forecast_samples(&[
                forecast_sample("pv", ts(100)),
                ForecastAccuracySample {
                    lead_kind: ForecastLeadKind::Far,
                    ..forecast_sample("pv", ts(100))
                },
            ])
            .unwrap();
        let near_only = store
            .query_forecast_accuracy(ts(0), ts(200), None, Some(ForecastLeadKind::Near))
            .unwrap();
        assert_eq!(near_only.len(), 1);
        assert_eq!(near_only[0].lead_kind, ForecastLeadKind::Near);
    }

    #[test]
    fn test_query_ticks_time_range_exclusive_upper_bound() {
        let store = SqliteHistoryStore::in_memory().unwrap();
        store
            .append_tick_samples(&[TickSample {
                ts: ts(1000),
                asset_id: "ev".into(),
                power_kw: 1.0,
                soc_pct: None,
                temperature_c: None,
                generation_limit_kw: None,
                curtailment_source: None,
                plugged: None,
            }])
            .unwrap();
        let rows = store.query_ticks(ts(0), ts(1000), None).unwrap();
        assert!(rows.is_empty(), "upper bound `to` must be exclusive");
        let rows = store.query_ticks(ts(0), ts(1001), None).unwrap();
        assert_eq!(rows.len(), 1);
    }

    #[test]
    fn test_open_creates_file_and_reopen_preserves_data() {
        let dir = std::env::temp_dir().join(format!("ven_history_test_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("history.sqlite");
        let path_str = path.to_str().unwrap();

        {
            let store = SqliteHistoryStore::open(path_str).unwrap();
            store
                .append_grid_sample(&GridSample {
                    ts: ts(42),
                    import_kw: 1.0,
                    export_kw: 0.0,
                    import_tariff_eur_kwh: None,
                    export_tariff_eur_kwh: None,
                    co2_g_kwh: None,
                    import_limit_kw: None,
                    export_limit_kw: None,
                    up_kw: None,
                    down_kw: None,
                })
                .unwrap();
        }
        {
            let store = SqliteHistoryStore::open(path_str).unwrap();
            let rows = store.query_grid(ts(0), ts(1000)).unwrap();
            assert_eq!(rows.len(), 1, "data must survive reopening the same file");
        }

        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn test_append_notification_roundtrip_and_since_filter() {
        use crate::entities::design_vocabulary::UserNotificationSeverity;
        use crate::entities::notification::UserNotification;
        let store = SqliteHistoryStore::in_memory().unwrap();
        let old = UserNotification::new(
            ts(100),
            UserNotificationSeverity::Warn,
            "VTN unreachable",
            None,
            None,
        );
        let new = UserNotification::new(
            ts(200),
            UserNotificationSeverity::Alert,
            "grid emergency",
            Some("ev".into()),
            Some("evt-1".into()),
        );
        store.append_notification(&old).unwrap();
        store.append_notification(&new).unwrap();

        let all = store.query_notifications(None, 100, None).unwrap();
        assert_eq!(
            all,
            vec![old.clone(), new.clone()],
            "roundtrip, oldest first"
        );

        let since = store.query_notifications(Some(ts(150)), 100, None).unwrap();
        assert_eq!(since, vec![new], "since filter keeps only newer rows");

        let pruned = store.prune_before(ts(150)).unwrap();
        assert_eq!(pruned, 1, "prune covers the notifications table");
    }

    #[test]
    fn test_update_notification_seen_bumps_count_and_last_seen() {
        use crate::entities::design_vocabulary::UserNotificationSeverity;
        use crate::entities::notification::UserNotification;
        let store = SqliteHistoryStore::in_memory().unwrap();
        let n = UserNotification::new(
            ts(100),
            UserNotificationSeverity::Alert,
            "storage error",
            None,
            None,
        )
        .with_dedup_key("storage-error");
        store.append_notification(&n).unwrap();

        store.update_notification_seen(n.id, 2, ts(400)).unwrap();

        let rows = store.query_notifications(None, 10, None).unwrap();
        assert_eq!(rows.len(), 1, "dedup hit must not add a row");
        assert_eq!(rows[0].count, 2);
        assert_eq!(rows[0].last_seen_at, ts(400));
        assert_eq!(rows[0].created_at, ts(100), "first occurrence preserved");
        assert_eq!(rows[0].message, "storage error");

        let missing = store.update_notification_seen(uuid::Uuid::new_v4(), 2, ts(500));
        assert!(
            matches!(missing, Err(DomainError::NotFound { .. })),
            "unknown id must surface NotFound, got {missing:?}"
        );
    }

    #[test]
    fn test_migrate_v4_backfills_count_and_last_seen_from_created_at() {
        // Build a v3 database by hand (pre-030 state) with one notification,
        // then let from_connection run the v4 migration against it.
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(schema::SCHEMA_V1).unwrap();
        conn.execute_batch(schema::SCHEMA_V2).unwrap();
        conn.execute_batch(schema::SCHEMA_V3).unwrap();
        conn.pragma_update(None, "user_version", 3).unwrap();
        conn.execute(
            "INSERT INTO notifications (id, created_at, severity, message, asset_id, event_id)
             VALUES (?1, ?2, 'WARN', 'VTN unreachable', NULL, NULL)",
            params![uuid::Uuid::new_v4().to_string(), 12345_i64],
        )
        .unwrap();

        let store = SqliteHistoryStore::from_connection(conn).expect("v3→v4 migration");
        let rows = store.query_notifications(None, 10, None).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].count, 1, "existing rows backfilled with count 1");
        assert_eq!(
            rows[0].last_seen_at, rows[0].created_at,
            "last_seen_at backfilled from created_at"
        );
        assert_eq!(rows[0].dedup_key, None);
    }

    #[test]
    fn test_migrate_v6_renames_export_limit_kw_column_preserving_data() {
        // Build a v5 database by hand (pre-rename state) with one tick_samples row using the
        // old column name, then let from_connection run the v6 rename migration against it.
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(schema::SCHEMA_V1).unwrap();
        conn.execute_batch(schema::SCHEMA_V2).unwrap();
        conn.execute_batch(schema::SCHEMA_V3).unwrap();
        conn.execute_batch(schema::SCHEMA_V4).unwrap();
        conn.execute_batch(schema::SCHEMA_V5).unwrap();
        conn.pragma_update(None, "user_version", 5).unwrap();
        conn.execute(
            "INSERT INTO tick_samples
                (ts, asset_id, power_kw, soc_pct, temperature_c, export_limit_kw, curtailment_source)
             VALUES (?1, 'pv', -2.0, NULL, NULL, -2.0, 'capacity')",
            params![100_i64],
        )
        .unwrap();

        let store = SqliteHistoryStore::from_connection(conn).expect("v5→v6 migration");
        let rows = store
            .query_ticks(from_unix(0).unwrap(), from_unix(200).unwrap(), Some("pv"))
            .unwrap();
        assert_eq!(rows.len(), 1, "existing row survives the column rename");
        assert_eq!(
            rows[0].generation_limit_kw,
            Some(-2.0),
            "data readable under the new column name after rename"
        );
    }

    #[test]
    fn test_migrate_v7_drops_plan_snapshots_table() {
        // Build a v6 database by hand with the (dead — R-63) plan_snapshots table still
        // present, then let from_connection run the v7 drop migration against it.
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(schema::SCHEMA_V1).unwrap();
        conn.execute_batch(schema::SCHEMA_V2).unwrap();
        conn.execute_batch(schema::SCHEMA_V3).unwrap();
        conn.execute_batch(schema::SCHEMA_V4).unwrap();
        conn.execute_batch(schema::SCHEMA_V5).unwrap();
        conn.execute_batch(schema::SCHEMA_V6).unwrap();
        conn.pragma_update(None, "user_version", 6).unwrap();
        conn.execute(
            "INSERT INTO plan_snapshots (created_at, horizon_start, horizon_end, plan_json)
             VALUES (100, 100, 100, '{}')",
            [],
        )
        .unwrap();

        let store = SqliteHistoryStore::from_connection(conn).expect("v6→v7 migration");
        let exists: i64 = store
            .lock()
            .unwrap()
            .query_row(
                "SELECT count(*) FROM sqlite_master WHERE type='table' AND name='plan_snapshots'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(exists, 0, "plan_snapshots table should be dropped by v7");
    }

    #[test]
    fn test_migrate_v9_adds_capacity_limit_columns_preserving_data() {
        // Build a v8 database by hand (pre-capacity-limit-columns state) with one grid_samples
        // row, then let from_connection run the v9 ADD COLUMN migration against it.
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(schema::SCHEMA_V1).unwrap();
        conn.execute_batch(schema::SCHEMA_V2).unwrap();
        conn.execute_batch(schema::SCHEMA_V3).unwrap();
        conn.execute_batch(schema::SCHEMA_V4).unwrap();
        conn.execute_batch(schema::SCHEMA_V5).unwrap();
        conn.execute_batch(schema::SCHEMA_V6).unwrap();
        conn.execute_batch(schema::SCHEMA_V7).unwrap();
        conn.execute_batch(schema::SCHEMA_V8).unwrap();
        conn.pragma_update(None, "user_version", 8).unwrap();
        conn.execute(
            "INSERT INTO grid_samples
                (ts, import_kw, export_kw, import_tariff_eur_kwh, export_tariff_eur_kwh, co2_g_kwh)
             VALUES (?1, 1.0, 0.0, 0.20, 0.05, 300.0)",
            params![100_i64],
        )
        .unwrap();

        let store = SqliteHistoryStore::from_connection(conn).expect("v8→v9 migration");
        let rows = store
            .query_grid(from_unix(0).unwrap(), from_unix(200).unwrap())
            .unwrap();
        assert_eq!(rows.len(), 1, "existing row survives the column addition");
        assert_eq!(
            rows[0].import_limit_kw, None,
            "pre-migration row reads back NULL, not a zero sentinel"
        );
        assert_eq!(rows[0].export_limit_kw, None);
        assert_eq!(
            rows[0].import_tariff_eur_kwh,
            Some(0.20),
            "existing data untouched"
        );
    }

    #[test]
    fn test_settings_put_get_delete_roundtrip() {
        use crate::controller::SettingsPort;
        let store = SqliteHistoryStore::in_memory().unwrap();
        assert_eq!(store.get_setting("comfort_curve", "ev").unwrap(), None);

        store
            .put_setting("comfort_curve", "ev", "[{\"fill\":0.8}]", ts(100))
            .unwrap();
        assert_eq!(
            store.get_setting("comfort_curve", "ev").unwrap().as_deref(),
            Some("[{\"fill\":0.8}]")
        );

        // Upsert replaces the value for the same (key, asset_id).
        store
            .put_setting("comfort_curve", "ev", "[{\"fill\":0.9}]", ts(200))
            .unwrap();
        assert_eq!(
            store.get_setting("comfort_curve", "ev").unwrap().as_deref(),
            Some("[{\"fill\":0.9}]")
        );

        store
            .put_setting("comfort_curve", "heater", "[]", ts(300))
            .unwrap();
        let mut all = store.settings_for_key("comfort_curve").unwrap();
        all.sort();
        assert_eq!(all.len(), 2, "one row per asset");

        assert!(store.delete_setting("comfort_curve", "ev").unwrap());
        assert!(!store.delete_setting("comfort_curve", "ev").unwrap());
        assert_eq!(store.get_setting("comfort_curve", "ev").unwrap(), None);
    }

    #[test]
    fn test_query_notifications_returns_newest_n_oldest_first() {
        use crate::entities::design_vocabulary::UserNotificationSeverity;
        use crate::entities::notification::UserNotification;
        let store = SqliteHistoryStore::in_memory().unwrap();
        for (i, msg) in ["a", "b", "c"].iter().enumerate() {
            store
                .append_notification(&UserNotification::new(
                    ts(100 * (i as i64 + 1)),
                    UserNotificationSeverity::Info,
                    *msg,
                    None,
                    None,
                ))
                .unwrap();
        }
        // limit 2 must keep the NEWEST two (b, c), oldest first — not (a, b).
        let got = store.query_notifications(None, 2, None).unwrap();
        let msgs: Vec<_> = got.iter().map(|n| n.message.as_str()).collect();
        assert_eq!(msgs, vec!["b", "c"]);
    }

    // ── plan_history (GB-25) ─────────────────────────────────────────────────

    fn plan_history_sample(
        created_at: DateTime<Utc>,
    ) -> crate::entities::history::PlanHistorySample {
        use crate::entities::plan::{SolveStatus, WarningKind};
        crate::entities::history::PlanHistorySample {
            plan_id: uuid::Uuid::new_v4(),
            created_at,
            trigger: "PERIODIC".to_string(),
            solver_ms: Some(123),
            solve_status: SolveStatus::Optimal,
            objective_eur: 1.5,
            friction_eur: 0.1,
            mip_gap_target: Some(0.02),
            warning_count: 1,
            warning_kinds: vec![WarningKind::StaleRateEstimate],
            c_energy_eur: Some(1.0),
            c_grid_eur: Some(0.1),
            c_wear_eur: Some(0.05),
            c_violations_eur: Some(0.0),
            c_peak_penalty_eur: Some(0.0),
        }
    }

    #[test]
    fn test_append_and_query_plan_history_roundtrip() {
        let store = SqliteHistoryStore::in_memory().unwrap();
        let row = plan_history_sample(ts(100));
        store
            .append_plan_history(std::slice::from_ref(&row))
            .unwrap();
        let rows = store.query_plan_history(ts(0), ts(200)).unwrap();
        assert_eq!(rows, vec![row]);
    }

    #[test]
    fn test_query_plan_history_time_range_exclusive_upper_bound() {
        let store = SqliteHistoryStore::in_memory().unwrap();
        store
            .append_plan_history(&[plan_history_sample(ts(1000))])
            .unwrap();
        assert!(store
            .query_plan_history(ts(0), ts(1000))
            .unwrap()
            .is_empty());
        assert_eq!(store.query_plan_history(ts(0), ts(1001)).unwrap().len(), 1);
    }

    #[test]
    fn test_append_and_query_plan_history_preserves_no_warnings_and_null_solver_ms() {
        let store = SqliteHistoryStore::in_memory().unwrap();
        let mut row = plan_history_sample(ts(100));
        row.solver_ms = None;
        row.warning_count = 0;
        row.warning_kinds = vec![];
        store.append_plan_history(&[row.clone()]).unwrap();
        let rows = store.query_plan_history(ts(0), ts(200)).unwrap();
        assert_eq!(rows, vec![row]);
    }

    #[test]
    fn test_prune_before_deletes_plan_history_by_created_at() {
        let store = SqliteHistoryStore::in_memory().unwrap();
        store
            .append_plan_history(&[plan_history_sample(ts(1)), plan_history_sample(ts(10_000))])
            .unwrap();
        let deleted = store.prune_before(ts(5000)).unwrap();
        assert_eq!(deleted, 1);
        let remaining = store.query_plan_history(ts(0), ts(20_000)).unwrap();
        assert_eq!(remaining.len(), 1);
        assert_eq!(remaining[0].created_at, ts(10_000));
    }

    #[test]
    fn test_migrate_v10_creates_plan_history_table() {
        // Build a v9 database by hand (pre-plan_history state), then let
        // from_connection run the v10 migration against it.
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(schema::SCHEMA_V1).unwrap();
        conn.execute_batch(schema::SCHEMA_V2).unwrap();
        conn.execute_batch(schema::SCHEMA_V3).unwrap();
        conn.execute_batch(schema::SCHEMA_V4).unwrap();
        conn.execute_batch(schema::SCHEMA_V5).unwrap();
        conn.execute_batch(schema::SCHEMA_V6).unwrap();
        conn.execute_batch(schema::SCHEMA_V7).unwrap();
        conn.execute_batch(schema::SCHEMA_V8).unwrap();
        conn.execute_batch(schema::SCHEMA_V9).unwrap();
        conn.pragma_update(None, "user_version", 9).unwrap();

        let store = SqliteHistoryStore::from_connection(conn).expect("v9→v10 migration");
        let exists: i64 = store
            .lock()
            .unwrap()
            .query_row(
                "SELECT count(*) FROM sqlite_master WHERE type='table' AND name='plan_history'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(exists, 1, "plan_history table should be created by v10");

        // Table is immediately usable post-migration.
        store
            .append_plan_history(&[plan_history_sample(ts(100))])
            .unwrap();
        assert_eq!(store.query_plan_history(ts(0), ts(200)).unwrap().len(), 1);
    }

    #[test]
    fn test_migrate_v11_adds_headroom_columns_preserving_data() {
        // Build a v10 database by hand (pre-headroom-columns state) with one
        // grid_samples row, then let from_connection run the v11 migration.
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(schema::SCHEMA_V1).unwrap();
        conn.execute_batch(schema::SCHEMA_V2).unwrap();
        conn.execute_batch(schema::SCHEMA_V3).unwrap();
        conn.execute_batch(schema::SCHEMA_V4).unwrap();
        conn.execute_batch(schema::SCHEMA_V5).unwrap();
        conn.execute_batch(schema::SCHEMA_V6).unwrap();
        conn.execute_batch(schema::SCHEMA_V7).unwrap();
        conn.execute_batch(schema::SCHEMA_V8).unwrap();
        conn.execute_batch(schema::SCHEMA_V9).unwrap();
        conn.execute_batch(schema::SCHEMA_V10).unwrap();
        conn.pragma_update(None, "user_version", 10).unwrap();
        conn.execute(
            "INSERT INTO grid_samples
                (ts, import_kw, export_kw, import_tariff_eur_kwh, export_tariff_eur_kwh, co2_g_kwh)
             VALUES (?1, 1.0, 0.0, 0.20, 0.05, 300.0)",
            params![100_i64],
        )
        .unwrap();

        let store = SqliteHistoryStore::from_connection(conn).expect("v10→v11 migration");
        let rows = store
            .query_grid(from_unix(0).unwrap(), from_unix(200).unwrap())
            .unwrap();
        assert_eq!(rows.len(), 1, "existing row survives the column addition");
        assert_eq!(
            rows[0].up_kw, None,
            "pre-migration row reads back NULL, not a zero sentinel"
        );
        assert_eq!(rows[0].down_kw, None);
    }

    #[test]
    fn migrate_v11_to_v12_keeps_tick_rows_and_converts_the_curtailment_source() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(schema::SCHEMA_V1).unwrap();
        conn.execute_batch(schema::SCHEMA_V2).unwrap();
        conn.execute_batch(schema::SCHEMA_V3).unwrap();
        conn.execute_batch(schema::SCHEMA_V4).unwrap();
        conn.execute_batch(schema::SCHEMA_V5).unwrap();
        conn.execute_batch(schema::SCHEMA_V6).unwrap();
        conn.execute_batch(schema::SCHEMA_V7).unwrap();
        conn.execute_batch(schema::SCHEMA_V8).unwrap();
        conn.execute_batch(schema::SCHEMA_V9).unwrap();
        conn.execute_batch(schema::SCHEMA_V10).unwrap();
        conn.execute_batch(schema::SCHEMA_V11).unwrap();
        conn.pragma_update(None, "user_version", 11).unwrap();
        conn.execute(
            "INSERT INTO tick_samples (ts, asset_id, power_kw, soc_pct) VALUES (?1, 'ev', 3.5, 42.0)",
            params![100_i64],
        )
        .unwrap();
        // R-101: v11 stored the source as a name; v12 stores the live code.
        conn.execute(
            "INSERT INTO tick_samples (ts, asset_id, power_kw, generation_limit_kw, curtailment_source)
             VALUES (?1, 'pv', -2.0, -2.0, 'capacity'), (?2, 'pv', -2.0, -2.0, 'plan')",
            params![110_i64, 120_i64],
        )
        .unwrap();

        let store = SqliteHistoryStore::from_connection(conn).expect("v11→v12 migration");
        let rows = store
            .query_ticks(from_unix(0).unwrap(), from_unix(200).unwrap(), Some("ev"))
            .unwrap();
        assert_eq!(rows.len(), 1, "existing row survives the column addition");
        assert_eq!(
            rows[0].plugged, None,
            "pre-migration row reads back NULL, not a 0 that would read as away"
        );
        let pv = store
            .query_ticks(from_unix(0).unwrap(), from_unix(200).unwrap(), Some("pv"))
            .unwrap();
        assert_eq!(
            pv.iter().map(|r| r.curtailment_source).collect::<Vec<_>>(),
            vec![Some(2.0), Some(1.0)],
            "stored names become the live codes"
        );
    }
}
