//! ClamAV client behind nas-antivirus. All machine changes run in a dedicated root unit.
pub mod definitions;
pub mod executor;
pub mod progress;
pub mod scan_cache;
pub mod scheduler;
pub mod types;

use crate::{
    http::error::ApiFailure,
    services::{
        database,
        notifications::{self, Notice, Tone},
        settings::{self, Section},
        system_packages,
    },
    utils::{self, Mode},
    widgets::services::tasks::{self, NewTask, TaskState, TaskUpdate},
};
use sqlx::SqlitePool;
use std::{
    path::Path,
    sync::LazyLock,
    time::{Duration, UNIX_EPOCH},
};
use tokio::{sync::Mutex, task::JoinHandle};
pub use types::*;

const UNIT: &str = "nas-os-antivirus.service";
const BUSY: &str = "an antivirus operation is already running";
/// The application that brings the engine, installed and removed with it.
pub const APP: &str = "nas-antivirus";
/// The application the antivirus belonged to, whose engine is handed over.
const FORMER_APP: &str = "nas-security-center";
const ENGINE: [&str; 2] = ["clamav", "clamav-freshclam"];
const INSTALL_PROGRESS: &str = "/var/lib/nas-os-app-packages/antivirus-install.progress";
const INSTALL_TASK: &str = "antivirus-install";
const UPDATE_TASK: &str = "antivirus-update";
const SCAN_TASK: &str = "antivirus-scan";
const FOLLOW_INTERVAL: Duration = Duration::from_secs(2);
static OPERATION: LazyLock<Mutex<Operation>> = LazyLock::new(|| Mutex::new(Operation::default()));
static CHANGE: LazyLock<Mutex<()>> = LazyLock::new(|| Mutex::new(()));

pub async fn load(db: &SqlitePool) -> Result<Settings, ApiFailure> {
    settings::read(db, Section::Antivirus).await
}

pub async fn status(db: &SqlitePool) -> Result<Status, ApiFailure> {
    let report = report().await;
    let installed = tokio::fs::try_exists("/usr/bin/clamscan")
        .await
        .unwrap_or(false);
    Ok(Status {
        settings: load(db).await?,
        operation: operation(&report).await,
        report,
        installed,
        definitions_at: definitions::updated_at(Path::new(definitions::FOLDER)).await,
    })
}

/// The running operation with how far it is.
async fn operation(report: &Report) -> Operation {
    let mut operation = OPERATION.lock().await.clone();
    match operation.phase.as_str() {
        "installing" => {
            if let Some((progress, step)) = install_progress(operation.started_at).await {
                operation.progress = Some(progress);
                operation.step = Some(step);
            }
        }
        "updating" if operation.step.is_none() => {
            operation.step = signature_step(&operation, report);
            let done = operation.step.as_ref().map_or(0.0, progress::signatures);
            operation.progress =
                Some(progress::INSTALLED + (progress::SIGNED - progress::INSTALLED) * done / 100.0);
        }
        "refreshing" => {
            operation.step = signature_step(&operation, report);
            operation.progress = operation.step.as_ref().map(progress::signatures);
        }
        "scanning" if written_by(&operation, report) => {
            operation.progress = scan_progress(report);
        }
        _ => {}
    }
    operation
}

/// Until the root job writes its report, the one there is of an earlier operation.
fn written_by(operation: &Operation, report: &Report) -> bool {
    report.updated_at >= operation.started_at
}

fn signature_step(operation: &Operation, report: &Report) -> Option<OperationStep> {
    report
        .step
        .clone()
        .filter(|_| written_by(operation, report))
}

/// What apt last wrote. The file of an earlier installation stays there until apt starts.
async fn install_progress(started_at: i64) -> Option<(f64, OperationStep)> {
    let modified = tokio::fs::metadata(INSTALL_PROGRESS)
        .await
        .ok()?
        .modified()
        .ok()?
        .duration_since(UNIX_EPOCH)
        .ok()?;
    if i64::try_from(modified.as_millis()).ok()? < started_at {
        return None;
    }
    progress::packages(&tokio::fs::read_to_string(INSTALL_PROGRESS).await.ok()?)
}

pub async fn report() -> Report {
    match database::beside("antivirus.result.json") {
        Some(path) => tokio::fs::read(path)
            .await
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default(),
        None => Report::default(),
    }
}

/// Scan progress when the file list is known. ClamAV provides no total for unplanned scans.
fn scan_progress(report: &Report) -> Option<f64> {
    (report.planned > 0).then(|| (report.scanned as f64 * 100.0 / report.planned as f64).min(100.0))
}

pub async fn save(db: &SqlitePool, input: Settings) -> Result<Settings, ApiFailure> {
    input.validate()?;
    let _change = CHANGE.lock().await;
    let current = load(db).await?;
    if current.enabled != input.enabled {
        return Err(ApiFailure::bad("use the antivirus enable action"));
    }
    if current.enabled {
        reserve("configuring").await?;
        let result = run_job(Job::Configure {
            settings: Box::new(input.clone()),
        })
        .await;
        finish(
            db,
            result
                .as_ref()
                .map(|_| ())
                .map_err(|error| ApiFailure::unavailable(error.1.clone())),
            false,
        )
        .await;
        result?;
    }
    settings::write(db, Section::Antivirus, &input).await?;
    scheduler::changed();
    Ok(input)
}

async fn reserve(phase: &str) -> Result<(), ApiFailure> {
    if !utils::is_real(Mode::Apps) {
        return Err(ApiFailure::unavailable(
            "Antivirus operations are not available on this installation.",
        ));
    }
    let mut operation = OPERATION.lock().await;
    if !operation.phase.is_empty() {
        return Err(ApiFailure::bad(BUSY));
    }
    *operation = Operation {
        phase: phase.to_owned(),
        started_at: utils::now_ms(),
        ..Operation::default()
    };
    Ok(())
}

pub async fn toggle(db: &SqlitePool, enabled: bool) -> Result<(), ApiFailure> {
    let _change = CHANGE.lock().await;
    reserve(if enabled { "installing" } else { "disabling" }).await?;
    let db = db.clone();
    tokio::spawn(async move {
        let followed = if enabled {
            follow(&db, INSTALL_TASK, "Antivirus installation").await
        } else {
            None
        };
        let result = async {
            if enabled {
                system_packages::install(APP, &ENGINE)
                    .await
                    .map_err(ApiFailure::unavailable)?;
                OPERATION.lock().await.phase = "updating".into();
            }
            run_job(if enabled { Job::Enable } else { Job::Disable }).await?;
            if enabled {
                let mut operation = OPERATION.lock().await;
                operation.progress = Some(progress::SIGNED);
                operation.step = Some(OperationStep {
                    kind: OperationStepKind::Settings,
                    name: None,
                    progress: None,
                });
            }
            let _change = CHANGE.lock().await;
            let mut config = load(&db).await?;
            config.enabled = enabled;
            run_job(Job::Configure {
                settings: Box::new(config.clone()),
            })
            .await?;
            settings::write(&db, Section::Antivirus, &config).await?;
            scheduler::changed();
            Ok(())
        }
        .await;
        if enabled && result.is_err() {
            let _ = run_job(Job::Disable).await;
        }
        conclude(&db, followed, &result).await;
        finish(&db, result, false).await;
    });
    Ok(())
}

/// Turns the engine on once its application is installed. One already on keeps its settings.
pub async fn activate(db: &SqlitePool) -> Result<(), ApiFailure> {
    if load(db).await?.enabled {
        return Ok(());
    }
    toggle(db, true).await
}

/// Refuses while an operation is running, so the engine is never removed under it.
pub async fn removable() -> Result<(), ApiFailure> {
    if OPERATION.lock().await.phase.is_empty() {
        Ok(())
    } else {
        Err(ApiFailure::bad(BUSY))
    }
}

/// Stops scans, signature updates and lifecycle units before the engine is removed. The settings
/// and the quarantine stay for a later installation.
pub async fn retire(db: &SqlitePool) -> Result<(), ApiFailure> {
    {
        let _change = CHANGE.lock().await;
        let mut config = load(db).await?;
        config.enabled = false;
        settings::write(db, Section::Antivirus, &config).await?;
        scheduler::changed();
    }
    if !utils::is_real(Mode::Apps) {
        return Ok(());
    }
    // A scan the scheduler started meanwhile ends first.
    while reserve("disabling").await.is_err() {
        tokio::time::sleep(FOLLOW_INTERVAL).await;
    }
    let result = async {
        run_job(Job::Disable).await?;
        run_job(Job::Forget).await
    }
    .await;
    finish(db, result, false).await;
    Ok(())
}

pub async fn scan(db: &SqlitePool, request: ScanRequest) -> Result<(), ApiFailure> {
    request.validate()?;
    let config = load(db).await?;
    if !config.enabled {
        return Err(ApiFailure::bad("antivirus is disabled"));
    }
    let options = config.options(request.kind).clone();
    launch(
        db,
        Job::Scan {
            request,
            options,
            auto_quarantine: config.auto_quarantine,
        },
        "scanning",
    )
    .await
}

/// Downloads the signatures now. FreshClam otherwise does it on its own, a few times a day.
pub async fn update_signatures(db: &SqlitePool) -> Result<(), ApiFailure> {
    if !load(db).await?.enabled {
        return Err(ApiFailure::bad("antivirus is disabled"));
    }
    reserve("refreshing").await?;
    let db = db.clone();
    tokio::spawn(async move {
        let followed = follow(&db, UPDATE_TASK, "Antivirus signature update").await;
        let result = run_job(Job::Update).await;
        conclude(&db, followed, &result).await;
        finish(&db, result, false).await;
    });
    Ok(())
}

/// An operation shown among the running ones, and what keeps its progress current.
struct Followed {
    task: &'static str,
    mirror: JoinHandle<()>,
}

/// The operation goes on also when it cannot be listed.
async fn follow(db: &SqlitePool, task: &'static str, name: &str) -> Option<Followed> {
    tasks::register(
        db,
        NewTask {
            id: task.to_owned(),
            source: APP.to_owned(),
            name: name.to_owned(),
            detail: String::new(),
            progress: None,
            pausable: false,
            cancellable: false,
        },
    )
    .await
    .ok()?;
    Some(Followed {
        task,
        mirror: mirror(db, task),
    })
}

fn mirror(db: &SqlitePool, task: &'static str) -> JoinHandle<()> {
    let db = db.clone();
    tokio::spawn(async move {
        let mut shown = None;
        loop {
            let report = report().await;
            let state = task_state(task, &operation(&report).await, &report);
            if shown.as_ref() != Some(&state) {
                let update = TaskUpdate {
                    detail: Some(state.0.clone()),
                    progress: Some(state.1),
                    ..TaskUpdate::default()
                };
                let _ = tasks::update(&db, task, update).await;
                shown = Some(state);
            }
            tokio::time::sleep(FOLLOW_INTERVAL).await;
        }
    })
}

/// The detail and the percentage of a task. A scan is read from its report, which goes on also when
/// the launcher restarts and only waits for it.
fn task_state(task: &str, operation: &Operation, report: &Report) -> (String, Option<u8>) {
    let (detail, progress) = if task != SCAN_TASK {
        let step = operation.step.as_ref();
        (
            step.map(OperationStep::label).unwrap_or_default(),
            operation.progress,
        )
    } else if !written_by(operation, report) {
        (String::new(), None)
    } else if report.planned > 0 {
        (
            format!("scanned:{}/{}", report.scanned, report.planned),
            scan_progress(report),
        )
    } else {
        (format!("scanned:{}", report.scanned), None)
    };
    (detail, progress.map(|percent| percent.round() as u8))
}

async fn conclude(db: &SqlitePool, followed: Option<Followed>, result: &Result<(), ApiFailure>) {
    let Some(Followed { task, mirror }) = followed else {
        return;
    };
    mirror.abort();
    let _ = mirror.await;
    close(db, task, result.as_ref().err().map(|failure| &*failure.1)).await;
}

/// A failure has its own antivirus notice, so the task adds none.
async fn close(db: &SqlitePool, task: &str, failure: Option<&str>) {
    let update = TaskUpdate {
        detail: Some(failure.unwrap_or_default().chars().take(120).collect()),
        progress: Some(failure.is_none().then_some(100)),
        state: Some(if failure.is_none() {
            TaskState::Done
        } else {
            TaskState::Failed
        }),
        ..TaskUpdate::default()
    };
    let _ = tasks::update_without_notification(db, task, update).await;
}

pub async fn forget_scanned(db: &SqlitePool) -> Result<(), ApiFailure> {
    if !load(db).await?.enabled {
        return Err(ApiFailure::bad("antivirus is disabled"));
    }
    launch(db, Job::Forget, "forgetting").await
}

pub async fn quarantine_action(
    db: &SqlitePool,
    action: &str,
    id: String,
) -> Result<(), ApiFailure> {
    if !identifier(&id) {
        return Err(ApiFailure::bad("invalid quarantine identifier"));
    }
    if !load(db).await?.enabled {
        return Err(ApiFailure::bad("antivirus is disabled"));
    }
    let job = match action {
        "quarantine" => Job::Quarantine { id },
        "restore" => Job::Restore { id },
        "delete" => Job::Delete { id },
        _ => return Err(ApiFailure::bad("invalid quarantine action")),
    };
    launch(db, job, "quarantine").await
}

async fn launch(db: &SqlitePool, job: Job, phase: &str) -> Result<(), ApiFailure> {
    reserve(phase).await?;
    let db = db.clone();
    let scan = matches!(job, Job::Scan { .. });
    tokio::spawn(async move {
        let followed = if scan {
            follow(&db, SCAN_TASK, "Antivirus scan").await
        } else {
            None
        };
        let result = run_job(job).await;
        conclude(&db, followed, &result).await;
        finish(&db, result, scan).await;
    });
    Ok(())
}

async fn run_job(job: Job) -> Result<(), ApiFailure> {
    let path = database::beside("antivirus.request.json")
        .ok_or_else(|| ApiFailure::unavailable("no antivirus state directory"))?;
    let bytes = serde_json::to_vec(&job)
        .map_err(|_| ApiFailure::unavailable("cannot encode antivirus request"))?;
    tokio::fs::write(&path, bytes)
        .await
        .map_err(|_| ApiFailure::unavailable("cannot write antivirus request"))?;
    let started = utils::now_ms();
    let result = utils::systemctl(&["start", UNIT], Duration::from_secs(24 * 60 * 60)).await;
    let _ = tokio::fs::remove_file(path).await;
    if let Err(fallback) = result {
        let report: Option<Report> = match database::beside("antivirus.result.json") {
            Some(path) => tokio::fs::read(path)
                .await
                .ok()
                .and_then(|bytes| serde_json::from_slice(&bytes).ok()),
            None => None,
        };
        let reason = report
            .filter(|report| report.updated_at >= started)
            .and_then(|report| report.operation_error)
            .unwrap_or(fallback);
        return Err(ApiFailure::unavailable(reason));
    }
    Ok(())
}

async fn finish(db: &SqlitePool, result: Result<(), ApiFailure>, scan: bool) {
    let reason = result.err().map(|failure| failure.1);
    let report = status(db)
        .await
        .ok()
        .map(|state| state.report)
        .unwrap_or_default();

    *OPERATION.lock().await = Operation {
        error: reason.clone(),
        ..Operation::default()
    };
    if scan || reason.is_some() {
        notify_scan(
            db,
            reason.map_or(Ok(()), |reason| Err(ApiFailure::unavailable(reason))),
            &report,
        )
        .await;
    }
}

async fn notify_scan(db: &SqlitePool, result: Result<(), ApiFailure>, report: &Report) {
    let reason = result.err().map(|error| error.1);
    let detected = report.found;
    let notice_reason = reason
        .clone()
        .unwrap_or_default()
        .chars()
        .take(120)
        .collect::<String>();
    let detail = reason.clone();
    let (tone, key, title, message) = if let Some(reason) = reason {
        (
            Tone::Error,
            "antivirusFailed",
            "Antivirus operation failed",
            reason,
        )
    } else if detected > 0 {
        (
            Tone::Warning,
            "antivirusThreats",
            "Antivirus alert",
            format!("{detected} threats detected."),
        )
    } else {
        (
            Tone::Success,
            "antivirusClean",
            "Antivirus scan completed",
            format!("{} files scanned. No threats detected.", report.scanned),
        )
    };
    let mut notice = Notice::new(key, title, message.chars().take(450).collect::<String>())
        .with("count", detected.to_string())
        .with("scanned", report.scanned.to_string())
        .with("reason", notice_reason);
    if let Some(detail) = detail {
        notice = notice.detail("antivirus", &detail, Some(UNIT)).await;
    }
    notifications::record(db, APP, tone, notice).await;
}

pub async fn resume(db: SqlitePool) {
    if !utils::is_real(Mode::Apps) {
        return;
    }
    if reserve("resuming").await.is_err() {
        return;
    }
    tokio::spawn(async move {
        let followed = Followed {
            task: SCAN_TASK,
            mirror: mirror(&db, SCAN_TASK),
        };
        let scanned = wait_for_operations().await;
        if scanned {
            let report = status(&db)
                .await
                .ok()
                .map(|state| state.report)
                .unwrap_or_default();
            let result = report
                .operation_error
                .map_or(Ok(()), |reason| Err(ApiFailure::unavailable(reason)));
            conclude(&db, Some(followed), &result).await;
            finish(&db, result, true).await;
            if reserve("resuming").await.is_err() {
                return;
            }
        } else {
            let interrupted = Err(ApiFailure::unavailable("interrupted"));
            conclude(&db, Some(followed), &interrupted).await;
        }
        // The launcher that followed them is gone, so nothing else would close them.
        for task in [INSTALL_TASK, UPDATE_TASK] {
            close(&db, task, Some("interrupted")).await;
        }
        system_packages::hand_over(FORMER_APP, APP).await;
        deliver_lifecycle_notices(&db).await;
        let result = resume_configuration(&db).await;
        finish(&db, result, false).await;
    });
}

/// Waits for privileged jobs left running by the previous launcher process.
async fn wait_for_operations() -> bool {
    let interrupted: Option<Job> = match database::beside("antivirus.request.json") {
        Some(path) => tokio::fs::read(path)
            .await
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok()),
        None => None,
    };
    let requested_scan = matches!(interrupted, Some(Job::Scan { .. }));
    let mut running_scan = false;
    let packages = format!("nas-os-app-packages@{APP}.service");
    loop {
        let mut waiting = false;
        for unit in [UNIT, packages.as_str()] {
            let active = tokio::process::Command::new("systemctl")
                .args(["is-active", unit])
                .output()
                .await
                .ok()
                .is_some_and(|output| {
                    matches!(
                        String::from_utf8_lossy(&output.stdout).trim(),
                        "active" | "activating" | "deactivating"
                    )
                });
            waiting |= active;
            if unit == UNIT && active && requested_scan {
                running_scan = true;
            }
        }
        if !waiting {
            break;
        }
        tokio::time::sleep(Duration::from_secs(2)).await;
    }
    running_scan
}

async fn resume_configuration(db: &SqlitePool) -> Result<(), ApiFailure> {
    let enabled = load(db).await.map(|config| config.enabled).unwrap_or(false);
    let installed = tokio::fs::try_exists("/usr/bin/freshclam")
        .await
        .unwrap_or(false);
    if enabled || installed {
        run_job(Job::Resume { enabled }).await?;
    }
    if enabled {
        let config = load(db).await?;
        run_job(Job::Configure {
            settings: Box::new(config),
        })
        .await?;
    }
    Ok(())
}

async fn deliver_lifecycle_notices(db: &SqlitePool) {
    let Some(path) = database::beside("antivirus.notices.json") else {
        return;
    };
    let notices: Vec<LifecycleNotice> = tokio::fs::read(path)
        .await
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default();
    let Some(marker) = database::beside("antivirus.notified") else {
        return;
    };
    let previous = tokio::fs::read_to_string(&marker)
        .await
        .ok()
        .and_then(|text| text.parse::<i64>().ok())
        .unwrap_or_default();
    let mut latest = previous;
    for notice in notices
        .into_iter()
        .filter(|notice| notice.at > previous)
        .take(20)
    {
        let result = notice
            .error
            .map_or(Ok(()), |reason| Err(ApiFailure::unavailable(reason)));
        notify_scan(
            db,
            result,
            &Report {
                found: notice.found,
                scanned: notice.scanned,
                ..Report::default()
            },
        )
        .await;
        latest = latest.max(notice.at);
    }
    let _ = tokio::fs::write(marker, latest.to_string()).await;
}

#[cfg(test)]
#[path = "../../../tests/apps/services/antivirus.rs"]
mod tests;
