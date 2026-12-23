//! The database of the tracing, `trace.db` beside the one of the launcher. The service writes the
//! readings, the launcher reads them for the page and writes the settings.

use super::{
    alerts::{Alert, RequestTotals},
    cgroups::{Kind, ProcessUse},
    settings::Settings,
};
use crate::{http::error::ApiFailure, services::database};
use serde::Serialize;
use sqlx::{
    migrate::Migrator,
    sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions, SqliteSynchronous},
    SqlitePool,
};
use std::{path::Path, time::Duration};
use tokio::sync::OnceCell;

pub static MIGRATOR: Migrator = sqlx::migrate!("./trace_migrations");

const FILE_NAME: &str = "trace.db";
pub const MINUTE_MS: i64 = 60_000;
pub const HOUR_MS: i64 = 60 * MINUTE_MS;
pub const DAY_MS: i64 = 24 * HOUR_MS;
const MONTH_MS: i64 = 30 * DAY_MS;

static SHARED: OnceCell<SqlitePool> = OnceCell::const_new();

pub async fn open(path: &Path) -> Result<SqlitePool, String> {
    if let Some(dir) = path.parent().filter(|dir| !dir.as_os_str().is_empty()) {
        tokio::fs::create_dir_all(dir)
            .await
            .map_err(|error| format!("cannot prepare the folder of the tracing: {error}"))?;
    }
    let options = SqliteConnectOptions::new()
        .filename(path)
        .create_if_missing(true)
        .journal_mode(SqliteJournalMode::Wal)
        .synchronous(SqliteSynchronous::Normal)
        .busy_timeout(Duration::from_secs(5));
    let pool = SqlitePoolOptions::new()
        .max_connections(2)
        .connect_with(options)
        .await
        .map_err(|error| format!("cannot open the database of the tracing: {error}"))?;
    MIGRATOR
        .run(&pool)
        .await
        .map_err(|error| format!("cannot prepare the database of the tracing: {error}"))?;
    Ok(pool)
}

/// The database of the tracing, opened once by the launcher.
pub async fn shared() -> Result<SqlitePool, ApiFailure> {
    SHARED
        .get_or_try_init(|| async {
            let path = database::beside(FILE_NAME)
                .ok_or_else(|| "no place for the database of the tracing".to_owned())?;
            open(&path).await
        })
        .await
        .cloned()
        .map_err(ApiFailure::unavailable)
}

pub fn location() -> Option<std::path::PathBuf> {
    database::beside(FILE_NAME)
}

fn failure(error: sqlx::Error) -> String {
    format!("the database of the tracing refused the request: {error}")
}

fn signed(value: u64) -> i64 {
    i64::try_from(value).unwrap_or(i64::MAX)
}

fn unsigned(value: i64) -> u64 {
    u64::try_from(value).unwrap_or(0)
}

pub async fn settings(pool: &SqlitePool) -> Settings {
    let stored: Option<(String,)> = sqlx::query_as("SELECT value FROM settings WHERE id = 1")
        .fetch_optional(pool)
        .await
        .ok()
        .flatten();
    stored
        .and_then(|(value,)| serde_json::from_str::<Settings>(&value).ok())
        .filter(|settings| settings.validate().is_ok())
        .unwrap_or_default()
}

pub async fn save_settings(pool: &SqlitePool, settings: &Settings) -> Result<(), String> {
    let value = serde_json::to_string(settings).map_err(|error| error.to_string())?;
    sqlx::query(
        "INSERT INTO settings (id, value) VALUES (1, ?)
         ON CONFLICT (id) DO UPDATE SET value = excluded.value",
    )
    .bind(value)
    .execute(pool)
    .await
    .map(drop)
    .map_err(failure)
}

/// The readings of one unit over one minute.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sample {
    pub unit: String,
    pub kind: Kind,
    pub memory: u64,
    pub memory_max: u64,
    pub cpu: u64,
    pub cpu_max: u64,
}

/// What systemd and the probes say of a unit, beside its readings.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct UnitState {
    pub capacity: Option<u64>,
    pub started_at: Option<i64>,
    pub restarts: u64,
    pub cpu_time_ms: u64,
    pub oom_kills: u64,
    pub response_ms: Option<u64>,
}

/// A unit whose highest memory went up, with the value it had before.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewPeak {
    pub unit: String,
    pub before: u64,
    pub now: u64,
}

/// Writes the samples of a minute and the state of every unit in one transaction.
pub async fn write_minute(
    pool: &SqlitePool,
    at: i64,
    entries: &[(Sample, UnitState)],
) -> Result<Vec<NewPeak>, String> {
    let mut transaction = pool.begin().await.map_err(failure)?;
    let mut peaks = Vec::new();
    for (sample, state) in entries {
        sqlx::query(
            "INSERT OR REPLACE INTO samples (unit, period, at, memory, memory_max, cpu, cpu_max)
             VALUES (?, 'minute', ?, ?, ?, ?, ?)",
        )
        .bind(&sample.unit)
        .bind(at)
        .bind(signed(sample.memory))
        .bind(signed(sample.memory_max))
        .bind(signed(sample.cpu))
        .bind(signed(sample.cpu_max))
        .execute(&mut *transaction)
        .await
        .map_err(failure)?;
        let before: Option<(i64,)> = sqlx::query_as("SELECT peak FROM units WHERE unit = ?")
            .bind(&sample.unit)
            .fetch_optional(&mut *transaction)
            .await
            .map_err(failure)?;
        let before = before.map_or(0, |(peak,)| unsigned(peak));
        if sample.memory_max > before {
            peaks.push(NewPeak {
                unit: sample.unit.clone(),
                before,
                now: sample.memory_max,
            });
        }
        sqlx::query(
            "INSERT INTO units (unit, kind, memory, cpu, capacity, peak, peak_at, started_at,
                                restarts, cpu_time, oom_kills, response_ms, seen_at)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
             ON CONFLICT (unit) DO UPDATE SET
                kind = excluded.kind, memory = excluded.memory, cpu = excluded.cpu,
                capacity = excluded.capacity,
                peak_at = CASE WHEN excluded.peak > units.peak THEN excluded.peak_at ELSE units.peak_at END,
                peak = MAX(units.peak, excluded.peak),
                started_at = excluded.started_at, restarts = excluded.restarts,
                cpu_time = excluded.cpu_time, oom_kills = excluded.oom_kills,
                response_ms = excluded.response_ms, seen_at = excluded.seen_at",
        )
        .bind(&sample.unit)
        .bind(sample.kind.as_str())
        .bind(signed(sample.memory))
        .bind(signed(sample.cpu))
        .bind(state.capacity.map(signed))
        .bind(signed(sample.memory_max))
        .bind(at)
        .bind(state.started_at)
        .bind(signed(state.restarts))
        .bind(signed(state.cpu_time_ms))
        .bind(signed(state.oom_kills))
        .bind(state.response_ms.map(signed))
        .bind(at)
        .execute(&mut *transaction)
        .await
        .map_err(failure)?;
    }
    transaction.commit().await.map_err(failure)?;
    Ok(peaks)
}

/// Folds the minutes of the hour starting at `hour` into one row a unit.
pub async fn roll_hour(pool: &SqlitePool, hour: i64) -> Result<(), String> {
    sqlx::query(
        "INSERT OR REPLACE INTO samples (unit, period, at, memory, memory_max, cpu, cpu_max)
         SELECT unit, 'hour', ?, CAST(AVG(memory) AS INTEGER), MAX(memory_max),
                CAST(AVG(cpu) AS INTEGER), MAX(cpu_max)
         FROM samples WHERE period = 'minute' AND at >= ? AND at < ?
         GROUP BY unit",
    )
    .bind(hour)
    .bind(hour)
    .bind(hour + HOUR_MS)
    .execute(pool)
    .await
    .map(drop)
    .map_err(failure)
}

/// Drops what is older than the history keeps, and the units no longer seen for a month.
pub async fn prune(pool: &SqlitePool, now: i64) -> Result<(), String> {
    let statements: [(&str, i64); 6] = [
        (
            "DELETE FROM samples WHERE period = 'minute' AND at < ?",
            now - DAY_MS,
        ),
        (
            "DELETE FROM samples WHERE period = 'hour' AND at < ?",
            now - MONTH_MS,
        ),
        ("DELETE FROM requests WHERE at < ?", now - DAY_MS),
        (
            "DELETE FROM operations WHERE started_at < ?",
            now - MONTH_MS,
        ),
        ("DELETE FROM alerts WHERE at < ?", now - MONTH_MS),
        ("DELETE FROM units WHERE seen_at < ?", now - MONTH_MS),
    ];
    for (statement, before) in statements {
        sqlx::query(statement)
            .bind(before)
            .execute(pool)
            .await
            .map_err(failure)?;
    }
    Ok(())
}

/// Removes the whole history at once, the settings stay.
pub async fn clear(pool: &SqlitePool) -> Result<(), String> {
    let mut transaction = pool.begin().await.map_err(failure)?;
    let statements = [
        "DELETE FROM samples",
        "DELETE FROM units",
        "DELETE FROM requests",
        "DELETE FROM operations",
        "DELETE FROM alerts",
        "DELETE FROM cursors",
    ];
    for statement in statements {
        sqlx::query(statement)
            .execute(&mut *transaction)
            .await
            .map_err(failure)?;
    }
    transaction.commit().await.map_err(failure)
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Point {
    pub at: i64,
    pub memory: u64,
    pub memory_max: u64,
    pub cpu: u64,
    pub cpu_max: u64,
}

/// The samples of a unit since `since`, by minute or by hour, the oldest first.
pub async fn series(
    pool: &SqlitePool,
    unit: &str,
    hourly: bool,
    since: i64,
) -> Result<Vec<Point>, String> {
    let rows: Vec<(i64, i64, i64, i64, i64)> = sqlx::query_as(
        "SELECT at, memory, memory_max, cpu, cpu_max FROM samples
         WHERE unit = ? AND period = ? AND at >= ? ORDER BY at",
    )
    .bind(unit)
    .bind(if hourly { "hour" } else { "minute" })
    .bind(since)
    .fetch_all(pool)
    .await
    .map_err(failure)?;
    Ok(rows
        .into_iter()
        .map(|(at, memory, memory_max, cpu, cpu_max)| Point {
            at,
            memory: unsigned(memory),
            memory_max: unsigned(memory_max),
            cpu: unsigned(cpu),
            cpu_max: unsigned(cpu_max),
        })
        .collect())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, utoipa::ToSchema)]
pub struct Peak {
    pub value: u64,
    pub at: i64,
}

/// The highest memory of every unit since `since`, from the minutes and the hours. SQLite takes
/// `at` from the row that holds the maximum, so one pass in the order of the key is enough. An hour
/// repeats the highest of its minutes, and the minute keeps the exact time.
pub async fn peaks_since(
    pool: &SqlitePool,
    since: i64,
) -> Result<std::collections::HashMap<String, Peak>, String> {
    let rows: Vec<(String, String, i64, i64)> = sqlx::query_as(
        "SELECT unit, period, MAX(memory_max), at FROM samples WHERE at >= ? GROUP BY unit, period",
    )
    .bind(since)
    .fetch_all(pool)
    .await
    .map_err(failure)?;
    let mut peaks = std::collections::HashMap::<String, Peak>::new();
    for (unit, period, value, at) in rows {
        let found = Peak {
            value: unsigned(value),
            at,
        };
        let peak = peaks.entry(unit).or_insert(found);
        if found.value > peak.value || (found.value == peak.value && period == "minute") {
            *peak = found;
        }
    }
    Ok(peaks)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnitRow {
    pub unit: String,
    pub kind: Kind,
    pub memory: u64,
    pub cpu: u64,
    pub capacity: Option<u64>,
    pub peak: Peak,
    pub started_at: Option<i64>,
    pub restarts: u64,
    pub cpu_time_ms: u64,
    pub response_ms: Option<u64>,
    pub seen_at: i64,
}

type UnitTuple = (
    String,
    String,
    i64,
    i64,
    Option<i64>,
    i64,
    i64,
    Option<i64>,
    i64,
    i64,
    Option<i64>,
    i64,
);

pub async fn units(pool: &SqlitePool) -> Result<Vec<UnitRow>, String> {
    let rows: Vec<UnitTuple> = sqlx::query_as(
        "SELECT unit, kind, memory, cpu, capacity, peak, peak_at, started_at, restarts, cpu_time,
                response_ms, seen_at
         FROM units ORDER BY unit",
    )
    .fetch_all(pool)
    .await
    .map_err(failure)?;
    Ok(rows
        .into_iter()
        .map(
            |(
                unit,
                kind,
                memory,
                cpu,
                capacity,
                peak,
                peak_at,
                started_at,
                restarts,
                cpu_time,
                response_ms,
                seen_at,
            )| UnitRow {
                unit,
                kind: Kind::parse(&kind),
                memory: unsigned(memory),
                cpu: unsigned(cpu),
                capacity: capacity.map(unsigned),
                peak: Peak {
                    value: unsigned(peak),
                    at: peak_at,
                },
                started_at,
                restarts: unsigned(restarts),
                cpu_time_ms: unsigned(cpu_time),
                response_ms: response_ms.map(unsigned),
                seen_at,
            },
        )
        .collect())
}

/// The last `minutes` samples of one unit, the oldest first.
pub async fn recent(pool: &SqlitePool, unit: &str, minutes: u32) -> Result<Vec<Point>, String> {
    let rows: Vec<(i64, i64, i64, i64, i64)> = sqlx::query_as(
        "SELECT at, memory, memory_max, cpu, cpu_max FROM samples
         WHERE unit = ? AND period = 'minute' ORDER BY at DESC LIMIT ?",
    )
    .bind(unit)
    .bind(minutes)
    .fetch_all(pool)
    .await
    .map_err(failure)?;
    Ok(rows
        .into_iter()
        .rev()
        .map(|(at, memory, memory_max, cpu, cpu_max)| Point {
            at,
            memory: unsigned(memory),
            memory_max: unsigned(memory_max),
            cpu: unsigned(cpu),
            cpu_max: unsigned(cpu_max),
        })
        .collect())
}

/// The average memory of every full hour of a unit, from the minutes, the oldest first.
pub async fn hourly_memory(
    pool: &SqlitePool,
    unit: &str,
    since: i64,
    until: i64,
) -> Result<Vec<u64>, String> {
    let rows: Vec<(i64,)> = sqlx::query_as(
        "SELECT CAST(AVG(memory) AS INTEGER) FROM samples
         WHERE unit = ? AND period = 'minute' AND at >= ? AND at < ?
         GROUP BY at / ? ORDER BY at / ?",
    )
    .bind(unit)
    .bind(since)
    .bind(until)
    .bind(HOUR_MS)
    .bind(HOUR_MS)
    .fetch_all(pool)
    .await
    .map_err(failure)?;
    Ok(rows.into_iter().map(|(memory,)| unsigned(memory)).collect())
}

/// The requests of one minute, by application.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Requests {
    pub count: u64,
    pub slow: u64,
    pub failed: u64,
    pub total_ms: u64,
    pub max_ms: u64,
}

pub async fn add_requests(
    pool: &SqlitePool,
    at: i64,
    rows: &[(String, Requests)],
) -> Result<(), String> {
    let mut transaction = pool.begin().await.map_err(failure)?;
    for (app, requests) in rows {
        sqlx::query(
            "INSERT INTO requests (app, at, count, slow, failed, total_ms, max_ms)
             VALUES (?, ?, ?, ?, ?, ?, ?)
             ON CONFLICT (app, at) DO UPDATE SET
                count = count + excluded.count, slow = slow + excluded.slow,
                failed = failed + excluded.failed, total_ms = total_ms + excluded.total_ms,
                max_ms = MAX(max_ms, excluded.max_ms)",
        )
        .bind(app)
        .bind(at)
        .bind(signed(requests.count))
        .bind(signed(requests.slow))
        .bind(signed(requests.failed))
        .bind(signed(requests.total_ms))
        .bind(signed(requests.max_ms))
        .execute(&mut *transaction)
        .await
        .map_err(failure)?;
    }
    transaction.commit().await.map_err(failure)
}

/// The requests of every application since `since`, summed.
pub async fn requests_since(
    pool: &SqlitePool,
    since: i64,
) -> Result<Vec<(String, Requests)>, String> {
    let rows: Vec<(String, i64, i64, i64, i64, i64)> = sqlx::query_as(
        "SELECT app, SUM(count), SUM(slow), SUM(failed), SUM(total_ms), MAX(max_ms)
         FROM requests WHERE at >= ? GROUP BY app ORDER BY app",
    )
    .bind(since)
    .fetch_all(pool)
    .await
    .map_err(failure)?;
    Ok(rows
        .into_iter()
        .map(|(app, count, slow, failed, total_ms, max_ms)| {
            (
                app,
                Requests {
                    count: unsigned(count),
                    slow: unsigned(slow),
                    failed: unsigned(failed),
                    total_ms: unsigned(total_ms),
                    max_ms: unsigned(max_ms),
                },
            )
        })
        .collect())
}

pub fn totals(rows: &[(String, Requests)]) -> Vec<RequestTotals> {
    rows.iter()
        .map(|(app, requests)| RequestTotals {
            app: app.clone(),
            count: requests.count,
            slow: requests.slow,
        })
        .collect()
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Operation {
    pub task: String,
    pub source: String,
    pub name: String,
    pub started_at: i64,
    pub duration_ms: u64,
    pub outcome: String,
}

/// Records an operation that ended and gives back the durations of the earlier ones of its kind.
pub async fn add_operation(
    pool: &SqlitePool,
    operation: &Operation,
    earlier: u32,
) -> Result<Vec<u64>, String> {
    let rows: Vec<(i64,)> = sqlx::query_as(
        "SELECT duration_ms FROM operations WHERE source = ? AND name = ? AND outcome = 'done'
         ORDER BY id DESC LIMIT ?",
    )
    .bind(&operation.source)
    .bind(&operation.name)
    .bind(earlier)
    .fetch_all(pool)
    .await
    .map_err(failure)?;
    sqlx::query(
        "INSERT INTO operations (task, source, name, started_at, duration_ms, outcome)
         VALUES (?, ?, ?, ?, ?, ?)",
    )
    .bind(&operation.task)
    .bind(&operation.source)
    .bind(&operation.name)
    .bind(operation.started_at)
    .bind(signed(operation.duration_ms))
    .bind(&operation.outcome)
    .execute(pool)
    .await
    .map_err(failure)?;
    Ok(rows
        .into_iter()
        .map(|(duration,)| unsigned(duration))
        .collect())
}

pub async fn operations(pool: &SqlitePool, limit: u32) -> Result<Vec<Operation>, String> {
    let rows: Vec<(String, String, String, i64, i64, String)> = sqlx::query_as(
        "SELECT task, source, name, started_at, duration_ms, outcome FROM operations
         ORDER BY id DESC LIMIT ?",
    )
    .bind(limit)
    .fetch_all(pool)
    .await
    .map_err(failure)?;
    Ok(rows
        .into_iter()
        .map(
            |(task, source, name, started_at, duration_ms, outcome)| Operation {
                task,
                source,
                name,
                started_at,
                duration_ms: unsigned(duration_ms),
                outcome,
            },
        )
        .collect())
}

/// When an alert of this cause was last notified.
pub async fn last_notified(
    pool: &SqlitePool,
    unit: &str,
    kind: &str,
) -> Result<Option<i64>, String> {
    let row: Option<(Option<i64>,)> =
        sqlx::query_as("SELECT MAX(at) FROM alerts WHERE unit = ? AND kind = ? AND notified = 1")
            .bind(unit)
            .bind(kind)
            .fetch_optional(pool)
            .await
            .map_err(failure)?;
    Ok(row.and_then(|(at,)| at))
}

/// When an alert of this cause was last recorded.
pub async fn last_alert(pool: &SqlitePool, unit: &str, kind: &str) -> Result<Option<i64>, String> {
    let row: Option<(Option<i64>,)> =
        sqlx::query_as("SELECT MAX(at) FROM alerts WHERE unit = ? AND kind = ?")
            .bind(unit)
            .bind(kind)
            .fetch_optional(pool)
            .await
            .map_err(failure)?;
    Ok(row.and_then(|(at,)| at))
}

pub async fn add_alert(
    pool: &SqlitePool,
    at: i64,
    alert: &Alert,
    notified: bool,
    processes: &[ProcessUse],
) -> Result<(), String> {
    let processes = serde_json::to_string(processes).map_err(|error| error.to_string())?;
    sqlx::query(
        "INSERT INTO alerts (at, unit, kind, value, normal, notified, processes)
         VALUES (?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(at)
    .bind(&alert.unit)
    .bind(alert.kind.as_str())
    .bind(signed(alert.value))
    .bind(signed(alert.normal))
    .bind(i64::from(notified))
    .bind(processes)
    .execute(pool)
    .await
    .map(drop)
    .map_err(failure)
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AlertRow {
    pub id: i64,
    pub at: i64,
    pub unit: String,
    pub kind: String,
    pub value: u64,
    pub normal: u64,
    pub notified: bool,
    pub processes: Vec<ProcessUse>,
}

type AlertRecord = (i64, i64, String, String, i64, i64, i64, String);

pub async fn alerts(pool: &SqlitePool, limit: u32) -> Result<Vec<AlertRow>, String> {
    let rows: Vec<AlertRecord> = sqlx::query_as(
        "SELECT id, at, unit, kind, value, normal, notified, processes FROM alerts
         ORDER BY id DESC LIMIT ?",
    )
    .bind(limit)
    .fetch_all(pool)
    .await
    .map_err(failure)?;
    Ok(rows
        .into_iter()
        .map(
            |(id, at, unit, kind, value, normal, notified, processes)| AlertRow {
                id,
                at,
                unit,
                kind,
                value: unsigned(value),
                normal: unsigned(normal),
                notified: notified != 0,
                processes: serde_json::from_str(&processes).unwrap_or_default(),
            },
        )
        .collect())
}

pub async fn cursor(pool: &SqlitePool, name: &str) -> Result<Option<i64>, String> {
    let row: Option<(i64,)> = sqlx::query_as("SELECT value FROM cursors WHERE name = ?")
        .bind(name)
        .fetch_optional(pool)
        .await
        .map_err(failure)?;
    Ok(row.map(|(value,)| value))
}

pub async fn set_cursor(pool: &SqlitePool, name: &str, value: i64) -> Result<(), String> {
    sqlx::query(
        "INSERT INTO cursors (name, value) VALUES (?, ?)
         ON CONFLICT (name) DO UPDATE SET value = excluded.value",
    )
    .bind(name)
    .bind(value)
    .execute(pool)
    .await
    .map(drop)
    .map_err(failure)
}

#[cfg(test)]
#[path = "../../../tests/services/performance/store.rs"]
mod tests;
