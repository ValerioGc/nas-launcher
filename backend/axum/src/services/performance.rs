//! Performance tracing of the NAS. The service `nas-os-trace.service` reads memory, processor and
//! times of every unit and keeps their history; the launcher shows it to the System Monitor, keeps
//! its settings, counts the requests it carries and turns the service and the watchdog on and off.

pub mod alerts;
pub mod cgroups;
pub mod requests;
pub mod settings;
pub mod store;
pub mod trace;

use crate::{
    http::error::ApiFailure,
    services::{manifest, watchdog},
    utils::{self, now_ms, Mode},
};
use cgroups::Kind;
use serde::{Deserialize, Serialize};
use settings::Settings;
use sqlx::SqlitePool;
use std::{path::PathBuf, time::Duration};
use store::{AlertRow, Operation, Peak, Point, DAY_MS};

pub const TRACE_UNIT: &str = "nas-os-trace.service";
const CONTROL_TIMEOUT: Duration = Duration::from_secs(30);
const STATE_TIMEOUT: Duration = Duration::from_secs(5);
const MONTH_MS: i64 = 30 * DAY_MS;
const SHOWN_OPERATIONS: u32 = 30;
const SHOWN_ALERTS: u32 = 50;
/// The drop-in that turns the watchdog on, one for the launcher and one for the gateway.
const WATCHDOG_DROPIN: &str = "nas-os.service.d/nas-os-watchdog.conf";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ServiceState {
    /// Started at boot.
    pub enabled: bool,
    pub running: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct WatchdogState {
    /// The drop-ins are in place.
    pub enabled: bool,
    /// The launcher that runs now is watched, which happens from its next start.
    pub applied: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct RequestSummary {
    pub count: u64,
    pub slow: u64,
    pub failed: u64,
    pub average_ms: u64,
    pub max_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct UnitView {
    pub id: String,
    pub kind: Kind,
    /// The name of an application, out of its manifest.
    pub name: Option<String>,
    pub memory: u64,
    pub cpu: u64,
    pub capacity: Option<u64>,
    pub peak_day: Option<Peak>,
    pub peak_month: Option<Peak>,
    pub peak_all: Peak,
    pub started_at: Option<i64>,
    pub restarts: u64,
    pub cpu_time_ms: u64,
    pub response_ms: Option<u64>,
    pub requests: Option<RequestSummary>,
    pub seen_at: i64,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Overview {
    /// Whether the machine can run the tracing, false in a development copy.
    pub available: bool,
    pub service: ServiceState,
    pub watchdog: WatchdogState,
    pub settings: Settings,
    pub defaults: Settings,
    pub units: Vec<UnitView>,
    pub operations: Vec<Operation>,
    pub alerts: Vec<AlertRow>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum Range {
    Day,
    Month,
}

#[derive(Debug, Clone, Copy, Deserialize, utoipa::ToSchema)]
#[serde(deny_unknown_fields)]
pub struct Switch {
    pub enabled: bool,
}

fn systemd_dir() -> PathBuf {
    utils::env_path("NAS_SYSTEMD_DIR", "/etc/systemd/system")
}

pub fn watchdog_dropin() -> PathBuf {
    systemd_dir().join(WATCHDOG_DROPIN)
}

pub async fn service_state() -> ServiceState {
    if !utils::is_real(Mode::Performance) {
        return ServiceState {
            enabled: false,
            running: false,
        };
    }
    let enabled = utils::systemctl(&["is-enabled", "--quiet", TRACE_UNIT], STATE_TIMEOUT)
        .await
        .is_ok();
    ServiceState {
        enabled,
        running: requests::running().await,
    }
}

async fn watchdog_state() -> WatchdogState {
    WatchdogState {
        enabled: tokio::fs::try_exists(watchdog_dropin())
            .await
            .unwrap_or(false),
        applied: watchdog::applied(),
    }
}

/// The name of every application among the units, read from the manifests.
async fn names(units: &[store::UnitRow]) -> Vec<Option<String>> {
    let mut names = Vec::with_capacity(units.len());
    for unit in units {
        names.push(match unit.kind {
            Kind::App => manifest::read(&unit.unit).await.map(|app| app.name),
            _ => None,
        });
    }
    names
}

fn summary(requests: &store::Requests) -> RequestSummary {
    RequestSummary {
        count: requests.count,
        slow: requests.slow,
        failed: requests.failed,
        average_ms: requests.total_ms.checked_div(requests.count).unwrap_or(0),
        max_ms: requests.max_ms,
    }
}

/// Everything the page of the System Monitor shows at once.
pub async fn overview(pool: &SqlitePool) -> Result<Overview, ApiFailure> {
    let now = now_ms();
    let units = store::units(pool).await.map_err(ApiFailure::unavailable)?;
    let day = store::peaks_since(pool, now - DAY_MS)
        .await
        .map_err(ApiFailure::unavailable)?;
    let month = store::peaks_since(pool, now - MONTH_MS)
        .await
        .map_err(ApiFailure::unavailable)?;
    let requests = store::requests_since(pool, now - DAY_MS)
        .await
        .map_err(ApiFailure::unavailable)?;
    let names = names(&units).await;
    let units = units
        .into_iter()
        .zip(names)
        .map(|(unit, name)| UnitView {
            name,
            kind: unit.kind,
            memory: unit.memory,
            cpu: unit.cpu,
            capacity: unit.capacity,
            peak_day: day.get(&unit.unit).copied(),
            peak_month: month.get(&unit.unit).copied(),
            peak_all: unit.peak,
            started_at: unit.started_at,
            restarts: unit.restarts,
            cpu_time_ms: unit.cpu_time_ms,
            response_ms: unit.response_ms,
            requests: requests
                .iter()
                .find(|(app, _)| *app == unit.unit)
                .map(|(_, requests)| summary(requests)),
            seen_at: unit.seen_at,
            id: unit.unit,
        })
        .collect();
    Ok(Overview {
        available: utils::is_real(Mode::Performance),
        service: service_state().await,
        watchdog: watchdog_state().await,
        settings: store::settings(pool).await,
        defaults: Settings::default(),
        units,
        operations: store::operations(pool, SHOWN_OPERATIONS)
            .await
            .map_err(ApiFailure::unavailable)?,
        alerts: store::alerts(pool, SHOWN_ALERTS)
            .await
            .map_err(ApiFailure::unavailable)?,
    })
}

/// The history of one unit, by minute over a day or by hour over a month.
pub async fn series(pool: &SqlitePool, unit: &str, range: Range) -> Result<Vec<Point>, ApiFailure> {
    if unit.is_empty()
        || unit.len() > 64
        || !unit
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '@')
    {
        return Err(ApiFailure::bad("not a traced unit"));
    }
    let (hourly, since) = match range {
        Range::Day => (false, now_ms() - DAY_MS),
        Range::Month => (true, now_ms() - MONTH_MS),
    };
    store::series(pool, unit, hourly, since)
        .await
        .map_err(ApiFailure::unavailable)
}

pub async fn save_settings(pool: &SqlitePool, input: Settings) -> Result<Settings, ApiFailure> {
    input.validate()?;
    store::save_settings(pool, &input)
        .await
        .map_err(ApiFailure::unavailable)?;
    Ok(input)
}

pub async fn clear(pool: &SqlitePool) -> Result<(), ApiFailure> {
    store::clear(pool).await.map_err(ApiFailure::unavailable)
}

/// Runs one action of the root helper `performance-control.sh`.
async fn control(action: &str) -> Result<(), ApiFailure> {
    if !utils::is_real(Mode::Performance) {
        return Err(ApiFailure::unavailable(
            "The performance tracing is not available on this installation.",
        ));
    }
    let unit = format!("nas-os-performance@{action}.service");
    utils::systemctl(&["start", &unit], CONTROL_TIMEOUT)
        .await
        .map_err(|reason| ApiFailure::unavailable(format!("{unit} failed: {reason}")))
}

pub async fn set_service(enabled: bool) -> Result<ServiceState, ApiFailure> {
    control(if enabled { "trace-on" } else { "trace-off" }).await?;
    Ok(service_state().await)
}

pub async fn set_watchdog(enabled: bool) -> Result<WatchdogState, ApiFailure> {
    control(if enabled {
        "watchdog-on"
    } else {
        "watchdog-off"
    })
    .await?;
    Ok(watchdog_state().await)
}

#[cfg(test)]
#[path = "../../tests/services/performance.rs"]
mod tests;
