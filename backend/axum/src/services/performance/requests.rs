//! Counts the requests the launcher carries to every application, only while the tracing runs. The
//! counts stay in memory and reach the database of the tracing once a minute. Names of files and
//! parameters are never kept, only the application, the time and whether it failed.

use super::store::{self, Requests, MINUTE_MS};
use crate::utils::now_ms;
use axum::http::{header, HeaderMap};
use std::{
    collections::BTreeMap,
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, AtomicU32, Ordering},
        Mutex,
    },
    time::Duration,
};

/// A request body larger than this is a transfer of a file, whose time says nothing.
const LARGEST_BODY: u64 = 1024 * 1024;
const FLUSH_EVERY: Duration = Duration::from_secs(60);
const RUNTIME: &str = "/run/nas-os-trace";

static ENABLED: AtomicBool = AtomicBool::new(false);
static SLOW_MS: AtomicU32 = AtomicU32::new(2000);
static COUNTS: Mutex<BTreeMap<String, Requests>> = Mutex::new(BTreeMap::new());

/// The folder systemd keeps while the tracing runs, `NAS_TRACE_RUNTIME` in the tests.
pub fn runtime() -> PathBuf {
    crate::utils::env_path("NAS_TRACE_RUNTIME", RUNTIME)
}

pub async fn running() -> bool {
    tokio::fs::metadata(runtime())
        .await
        .is_ok_and(|metadata| metadata.is_dir())
}

/// Whether the time of this request is worth counting.
pub fn measured(headers: &HeaderMap) -> bool {
    if !ENABLED.load(Ordering::Relaxed) || headers.contains_key(header::UPGRADE) {
        return false;
    }
    if headers.contains_key(header::TRANSFER_ENCODING) {
        return false;
    }
    headers
        .get(header::CONTENT_LENGTH)
        .and_then(|value| value.to_str().ok()?.parse::<u64>().ok())
        .is_none_or(|length| length <= LARGEST_BODY)
}

pub fn record(app: &str, elapsed: Duration, failed: bool) {
    let millis = u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX);
    let slow = millis >= u64::from(SLOW_MS.load(Ordering::Relaxed));
    let Ok(mut counts) = COUNTS.lock() else {
        return;
    };
    if !counts.contains_key(app) {
        counts.insert(app.to_owned(), Requests::default());
    }
    let Some(entry) = counts.get_mut(app) else {
        return;
    };
    entry.count += 1;
    entry.slow += u64::from(slow);
    entry.failed += u64::from(failed);
    entry.total_ms = entry.total_ms.saturating_add(millis);
    entry.max_ms = entry.max_ms.max(millis);
}

/// Turns the counting on or off, and sets the time past which a request is slow.
pub fn configure(enabled: bool, slow_ms: u32) {
    ENABLED.store(enabled, Ordering::Relaxed);
    SLOW_MS.store(slow_ms, Ordering::Relaxed);
}

/// The counts since the last call, emptied.
pub fn take() -> Vec<(String, Requests)> {
    COUNTS
        .lock()
        .map(|mut counts| std::mem::take(&mut *counts).into_iter().collect())
        .unwrap_or_default()
}

/// Once a minute follows the state of the tracing and writes the counts of the minute.
pub async fn keep() {
    let mut every = tokio::time::interval(FLUSH_EVERY);
    every.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        every.tick().await;
        flush(running().await).await;
    }
}

pub async fn flush(active: bool) {
    if !active {
        configure(false, SLOW_MS.load(Ordering::Relaxed));
        take();
        return;
    }
    let Ok(pool) = store::shared().await else {
        return;
    };
    let settings = store::settings(&pool).await;
    let counts = take();
    configure(true, settings.thresholds.slow_request_ms);
    if counts.is_empty() {
        return;
    }
    let minute = now_ms() / MINUTE_MS * MINUTE_MS;
    if let Err(reason) = store::add_requests(&pool, minute, &counts).await {
        eprintln!("the requests of the minute were not traced: {reason}");
    }
}

#[cfg(test)]
#[path = "../../../tests/services/performance/requests.rs"]
mod tests;
