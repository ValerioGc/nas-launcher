//! SSH access of the user who installed the NAS, from the local network alone. The setting is a file
//! beside the database, which `apply-ssh.sh` reads as root at boot and after a change. The console
//! tool writes the same file, so it is never copied into the database. Without it SSH is closed.

use crate::{
    http::error::ApiFailure,
    services::{
        database,
        notifications::{self, Notice, Tone},
    },
    utils::{self, Mode},
};
use serde::{Deserialize, Serialize};
use sqlx::SqlitePool;
use std::{
    future::Future,
    path::{Path, PathBuf},
    time::Duration,
};
use tokio::sync::Mutex;

const REPORT: &str = "/run/nas-os-ssh/status";
/// Left by the installer on a NAS where SSH was open before this setting existed.
const KEPT: &str = "ssh-kept";
const APP: &str = "nas-security-center";
const STATUS_UNIT: &str = "nas-os-ssh@status.service";
const APPLY_UNIT: &str = "nas-os-ssh@apply.service";
const STATUS_TIMEOUT: Duration = Duration::from_secs(20);
/// The first activation installs a Debian package.
const APPLY_TIMEOUT: Duration = Duration::from_secs(620);

static APPLY: Mutex<()> = Mutex::const_new(());

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Setting {
    pub enabled: bool,
    pub keys_only: bool,
}

impl Setting {
    pub fn parse(text: &str) -> Option<Self> {
        let (state, method) = text.split_once(' ')?;
        let enabled = match state {
            "on" => true,
            "off" => false,
            _ => return None,
        };
        let keys_only = match method {
            "keys" => true,
            "password" => false,
            _ => return None,
        };
        Some(Self { enabled, keys_only })
    }

    pub fn document(self) -> String {
        format!(
            "{} {}",
            if self.enabled { "on" } else { "off" },
            if self.keys_only { "keys" } else { "password" }
        )
    }
}

/// How sign-ins are accepted once SSH is on.
#[derive(Debug, Clone, Copy, Deserialize, utoipa::ToSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct SshAccess {
    pub keys_only: bool,
}

/// What does not match the setting.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub enum SshProblem {
    /// Off, but port 22 still accepts the local network
    NotClosed,
    /// On, but port 22 is still closed
    NotOpened,
    /// On, but the ssh service of Debian is not running
    ServerStopped,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct SshStatus {
    /// Whether SSH can be managed here, never outside a real NAS
    pub available: bool,
    pub enabled: bool,
    pub keys_only: bool,
    /// A change is being applied
    pub busy: bool,
    /// Whether openssh-server is on the machine, installed at the first activation otherwise
    pub installed: bool,
    /// The user who installed the NAS, the only one allowed to connect
    pub admin: Option<String>,
    /// Public keys that user can already sign in with
    pub keys: u32,
    pub problem: Option<SshProblem>,
}

/// What the root helper wrote about the machine.
#[derive(Debug, Default, PartialEq, Eq)]
struct Report {
    port: String,
    server: String,
    admin: Option<String>,
    keys: u32,
    failure: Option<String>,
}

impl Report {
    fn parse(text: &str) -> Self {
        let mut report = Self::default();
        for (key, value) in text.lines().filter_map(|line| line.split_once('=')) {
            let value = value.trim().to_owned();
            match key {
                "port" => report.port = value,
                "server" => report.server = value,
                "admin" => report.admin = Some(value).filter(|name| !name.is_empty()),
                "keys" => report.keys = value.parse().unwrap_or_default(),
                "failure" => report.failure = Some(value).filter(|code| !code.is_empty()),
                _ => {}
            }
        }
        report
    }

    async fn read() -> Self {
        Self::parse(&tokio::fs::read_to_string(REPORT).await.unwrap_or_default())
    }
}

fn problem(setting: Setting, report: &Report) -> Option<SshProblem> {
    if setting.enabled {
        return if report.server != "active" {
            Some(SshProblem::ServerStopped)
        } else if report.port != "open" {
            Some(SshProblem::NotOpened)
        } else {
            None
        };
    }
    (report.port != "closed" && report.server != "missing").then_some(SshProblem::NotClosed)
}

fn describe(available: bool, busy: bool, setting: Setting, report: Report) -> SshStatus {
    SshStatus {
        available,
        enabled: setting.enabled,
        keys_only: setting.keys_only,
        busy,
        installed: matches!(report.server.as_str(), "active" | "stopped"),
        problem: if available && !busy {
            problem(setting, &report)
        } else {
            None
        },
        admin: report.admin,
        keys: report.keys,
    }
}

async fn saved(file: Option<PathBuf>) -> Setting {
    let Some(file) = file else {
        return Setting::default();
    };
    let text = tokio::fs::read_to_string(file).await.unwrap_or_default();
    Setting::parse(&text).unwrap_or_default()
}

async fn keep(file: &Path, setting: Setting) -> std::io::Result<()> {
    let temporary = file.with_extension("new");
    tokio::fs::write(&temporary, setting.document()).await?;
    tokio::fs::rename(&temporary, file).await
}

fn setting_file() -> Option<PathBuf> {
    database::beside("ssh")
}

pub async fn status() -> Result<SshStatus, ApiFailure> {
    if !utils::is_real(Mode::Firewall) {
        return Ok(describe(
            false,
            false,
            Setting::default(),
            Report::default(),
        ));
    }
    let Ok(_guard) = APPLY.try_lock() else {
        let setting = saved(setting_file()).await;
        return Ok(describe(true, true, setting, Report::read().await));
    };
    current().await
}

async fn current() -> Result<SshStatus, ApiFailure> {
    utils::systemctl(&["start", STATUS_UNIT], STATUS_TIMEOUT)
        .await
        .map_err(|reason| ApiFailure::unavailable(format!("the SSH state is unknown: {reason}")))?;
    let setting = saved(setting_file()).await;
    Ok(describe(true, false, setting, Report::read().await))
}

/// Keeps the setting and applies it. A refused activation puts the previous setting back, while a
/// refused closing keeps the request, so the next start of the NAS closes the port.
async fn apply_setting(
    file: Option<PathBuf>,
    wanted: Setting,
    apply: impl Future<Output = Result<(), ApiFailure>>,
) -> Result<(), ApiFailure> {
    let file = file.ok_or_else(|| ApiFailure::unavailable("no state directory for SSH"))?;
    let unkept = |error| ApiFailure::unavailable(format!("cannot keep the SSH setting: {error}"));
    let previous = saved(Some(file.clone())).await;
    keep(&file, wanted).await.map_err(unkept)?;
    let applied = apply.await;
    if applied.is_err() && wanted.enabled {
        keep(&file, previous).await.map_err(unkept)?;
    }
    applied
}

/// The code of the helper when it gave one, so the interface explains it in its language.
async fn run() -> Result<(), ApiFailure> {
    let Err(reason) = utils::systemctl(&["start", APPLY_UNIT], APPLY_TIMEOUT).await else {
        return Ok(());
    };
    eprintln!("<4>SSH was not applied: {reason}");
    Err(ApiFailure::unavailable(
        match Report::read().await.failure {
            Some(code) => format!("ssh_{code}"),
            None => format!("the SSH access was not applied: {reason}"),
        },
    ))
}

async fn change(wanted: Setting) -> Result<SshStatus, ApiFailure> {
    if !utils::is_real(Mode::Firewall) {
        return Err(ApiFailure::unavailable(
            "SSH is not managed on this installation",
        ));
    }
    let _guard = APPLY.lock().await;
    apply_setting(setting_file(), wanted, run()).await?;
    current().await
}

pub async fn enable(db: &SqlitePool, input: SshAccess) -> Result<SshStatus, ApiFailure> {
    let status = change(Setting {
        enabled: true,
        keys_only: input.keys_only,
    })
    .await?;
    let notice = opened(status.admin.as_deref().unwrap_or_default());
    notifications::record(db, APP, Tone::Info, notice).await;
    Ok(status)
}

pub async fn disable(db: &SqlitePool) -> Result<SshStatus, ApiFailure> {
    let keys_only = saved(setting_file()).await.keys_only;
    let result = change(Setting {
        enabled: false,
        keys_only,
    })
    .await;
    if result.is_ok() {
        notifications::record(db, APP, Tone::Info, closed()).await;
    }
    result
}

/// Closes SSH at the end of the wizard, which needs it open until then.
pub async fn close_after_setup(db: &SqlitePool) {
    if !utils::is_real(Mode::Firewall) {
        return;
    }
    if let Err(failure) = disable(db).await {
        report_open(db, &failure.1).await;
    }
}

/// Tells at startup about an SSH access left open by an update, or that should be closed and is not.
pub async fn report_saved(db: SqlitePool) {
    if !utils::is_real(Mode::Firewall) {
        return;
    }
    if let Some(marker) = database::beside(KEPT) {
        if tokio::fs::remove_file(marker).await.is_ok() {
            notifications::record(&db, APP, Tone::Warning, kept()).await;
        }
    }
    match status().await {
        Ok(status) if status.problem == Some(SshProblem::NotClosed) => {
            report_open(&db, "port 22 accepts connections from the local network").await;
        }
        Ok(_) => {}
        Err(failure) => eprintln!("<4>{}", failure.1),
    }
}

async fn report_open(db: &SqlitePool, reason: &str) {
    let notice = not_closed()
        .detail("ssh", reason, Some("nas-os-ssh.service"))
        .await;
    notifications::record(db, APP, Tone::Warning, notice).await;
}

fn opened(user: &str) -> Notice {
    Notice::new(
        "sshOn",
        "SSH access enabled",
        format!("The user {user} can connect over SSH from the local network."),
    )
    .with("user", user)
}

fn closed() -> Notice {
    Notice::new(
        "sshOff",
        "SSH access disabled",
        "SSH connections to the NAS are refused. The access can be enabled in Security Center.",
    )
}

fn kept() -> Notice {
    Notice::new(
        "sshKept",
        "SSH access enabled",
        "The NAS accepts SSH connections from the local network, as before the update. The access \
         can be disabled in Security Center.",
    )
}

fn not_closed() -> Notice {
    Notice::new(
        "sshNotClosed",
        "SSH access not closed",
        "SSH is disabled, but the NAS still accepts connections from the local network.",
    )
}

#[cfg(test)]
#[path = "../../../../tests/apps/services/nas_system_settings/ssh.rs"]
mod tests;
