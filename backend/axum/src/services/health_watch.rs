//! Notices the processes of the NAS that stop answering while their unit still runs. Once a minute
//! the launcher sends a request to every running application and to the encryption engine. After
//! three misses in a row a notification offers to restart it, at most once an hour for the same
//! process. The restart happens only if the process still does not answer.

use crate::{
    apps::services::cipher,
    http::{error::ApiFailure, proxy},
    services::{
        lifecycle::{self, Action},
        manifest,
        notifications::{self, Notice, Tone},
        process_control::{self, ProcessRequest},
    },
    utils::{self, Mode},
};
use axum::http::{header, Request};
use http_body_util::Empty;
use hyper::body::Bytes;
use hyper_util::rt::TokioIo;
use serde::Serialize;
use sqlx::SqlitePool;
use std::{
    collections::HashMap,
    path::Path,
    time::{Duration, Instant},
};

const EVERY: Duration = Duration::from_secs(60);
const PROBE_TIMEOUT: Duration = Duration::from_secs(5);
const MISSES: u32 = 3;
const QUIET: Duration = Duration::from_secs(60 * 60);
const STATE_TIMEOUT: Duration = Duration::from_secs(5);
pub const ENGINE: &str = "nas-cipher";
const ENGINE_UNIT: &str = "nas-cipher.service";
pub const NOTICE: &str = "processNotResponding";

/// Whether the process behind `socket` answers a request at all, whatever its status.
pub async fn answers(socket: &Path) -> bool {
    let probe = async {
        let stream = proxy::connect(socket).await.ok()?;
        let (mut sender, connection) = hyper::client::conn::http1::handshake(TokioIo::new(stream))
            .await
            .ok()?;
        let request = Request::builder()
            .uri("/health")
            .header(header::HOST, "nas-os")
            .body(Empty::<Bytes>::new())
            .ok()?;
        // The connection lives inside the probe, so the timeout closes it with the request.
        tokio::select! {
            biased;
            response = sender.send_request(request) => response.ok(),
            _ = connection => None,
        }
    };
    tokio::time::timeout(PROBE_TIMEOUT, probe)
        .await
        .ok()
        .flatten()
        .is_some()
}

/// The misses of every process and when each was last notified.
#[derive(Debug, Default)]
pub struct Watch {
    misses: HashMap<String, u32>,
    notified: HashMap<String, Instant>,
}

impl Watch {
    /// Takes the answer of one probe and says whether it is time to notify.
    pub fn observe(&mut self, id: &str, answered: bool, now: Instant) -> bool {
        if answered {
            self.misses.remove(id);
            return false;
        }
        let misses = self.misses.entry(id.to_owned()).or_default();
        *misses += 1;
        if *misses < MISSES {
            return false;
        }
        let quiet = self
            .notified
            .get(id)
            .is_none_or(|last| now.duration_since(*last) >= QUIET);
        if quiet {
            self.notified.insert(id.to_owned(), now);
        }
        quiet
    }

    /// Forgets a process that no longer runs.
    pub fn keep_only(&mut self, running: &[String]) {
        self.misses.retain(|id, _| running.contains(id));
    }
}

async fn engine_running() -> bool {
    utils::systemctl(&["is-active", "--quiet", ENGINE_UNIT], STATE_TIMEOUT)
        .await
        .is_ok()
}

/// The running processes the launcher manages, with their socket and the name shown.
async fn watched() -> Vec<(String, String, std::path::PathBuf)> {
    let apps = manifest::all().await;
    let ids: Vec<String> = apps.iter().map(|app| app.id.clone()).collect();
    let running = lifecycle::running(&ids).await;
    let mut found: Vec<_> = apps
        .into_iter()
        .filter(|app| running.get(&app.id).copied().unwrap_or(false))
        .map(|app| (app.id, app.name, app.socket))
        .collect();
    if engine_running().await {
        found.push((ENGINE.to_owned(), "nas-cipher".to_owned(), cipher::socket()));
    }
    found
}

async fn notify(db: &SqlitePool, id: &str, name: &str) {
    let source = if id == ENGINE {
        "nas-security-center"
    } else {
        "nas-app-manager"
    };
    notifications::record(
        db,
        source,
        Tone::Warning,
        Notice::new(
            NOTICE,
            "Process not responding",
            format!("{name} does not answer while its service still runs."),
        )
        .with("process", id)
        .with("name", name),
    )
    .await;
}

/// One round of probes.
pub async fn check(db: &SqlitePool, watch: &mut Watch) {
    let processes = watched().await;
    let ids: Vec<String> = processes.iter().map(|(id, _, _)| id.clone()).collect();
    watch.keep_only(&ids);
    let answered =
        futures_util::future::join_all(processes.iter().map(|(_, _, socket)| answers(socket)))
            .await;
    for ((id, name, _), answered) in processes.into_iter().zip(answered) {
        if watch.observe(&id, answered, Instant::now()) {
            notify(db, &id, &name).await;
        }
    }
}

/// Probes the processes once a minute for as long as the launcher runs.
pub async fn run(db: SqlitePool) {
    if !utils::is_real(Mode::Apps) {
        return;
    }
    let mut watch = Watch::default();
    let mut every = tokio::time::interval(EVERY);
    every.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        every.tick().await;
        check(&db, &mut watch).await;
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Recovery {
    /// False when the process answered again before the restart.
    pub restarted: bool,
}

/// The main process of the engine and its start time, as `/proc` gives them.
async fn engine_process() -> Result<(u32, u64), ApiFailure> {
    let gone = || ApiFailure::missing("the encryption engine is not running");
    let pid: u32 = utils::systemctl_output(
        &["show", "--property=MainPID", "--value", ENGINE_UNIT],
        STATE_TIMEOUT,
    )
    .await
    .map_err(ApiFailure::unavailable)?
    .trim()
    .parse()
    .ok()
    .filter(|pid| *pid > 0)
    .ok_or_else(gone)?;
    let stat = tokio::fs::read_to_string(format!("/proc/{pid}/stat"))
        .await
        .map_err(|_| gone())?;
    let started = stat
        .rsplit_once(')')
        .and_then(|(_, rest)| rest.split_whitespace().nth(19)?.parse().ok())
        .ok_or_else(gone)?;
    Ok((pid, started))
}

/// Restarts a process that still does not answer, from the button of its notification.
pub async fn recover(id: &str) -> Result<Recovery, ApiFailure> {
    if id == ENGINE {
        if answers(&cipher::socket()).await {
            return Ok(Recovery { restarted: false });
        }
        let (pid, started) = engine_process().await?;
        process_control::act(
            pid,
            ProcessRequest {
                action: process_control::Action::Restart,
                started,
            },
        )
        .await?;
        return Ok(Recovery { restarted: true });
    }
    if !manifest::is_identifier(id) {
        return Err(ApiFailure::bad(format!(
            "not an application identifier: {id}"
        )));
    }
    let app = manifest::read(id)
        .await
        .ok_or_else(|| ApiFailure::missing(format!("unknown application: {id}")))?;
    if answers(&app.socket).await {
        return Ok(Recovery { restarted: false });
    }
    lifecycle::run(id, Action::Restart).await?;
    Ok(Recovery { restarted: true })
}

#[cfg(test)]
#[path = "../../tests/services/health_watch.rs"]
mod tests;
