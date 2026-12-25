//! Coordinated updates for the wizard, gateway, launcher and encryption engine.
//!
//! Downloads available component releases and verifies their published checksums.
//! The privileged update unit installs them in wizard, gateway, launcher order.
//! A shared backup supports rollback if installation or health checks fail. The encryption engine,
//! installed only once activated, goes first through its own unit, which puts its previous
//! version back when the new one does not start.

use crate::{
    http::error::ApiFailure,
    services::{
        database, mail_events,
        notifications::{self, Notice, Tone},
        packages::{catalogue::Provider, credentials, forge},
        session::{Session, SessionData},
        settings::{self, Section},
    },
    utils::{self, now_ms, Mode},
    widgets::services::tasks::{self, NewTask, TaskState, TaskUpdate},
};
use serde::{Deserialize, Serialize};
use sqlx::SqlitePool;
use std::{collections::BTreeMap, path::PathBuf, time::Duration};
use tokio::process::Command;

/// The unit that installs the downloaded releases and restarts what they replaced, installed by
/// `system/packages/ui_installation/`.
const UPDATE_UNIT: &str = "nas-os-update.service";
/// Written and enabled by the update helper before it installs, it checks the NAS after the restart.
const VERIFY_UNIT: &str = "nas-os-update-verify.service";
const COMMAND_TIMEOUT: Duration = Duration::from_secs(60);
const VERSION_TIMEOUT: Duration = Duration::from_secs(5);

/// Independently versioned NAS component, ordered by wizard, gateway, and launcher
/// installation.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, utoipa::ToSchema,
)]
#[serde(rename_all = "lowercase")]
pub enum Component {
    Wizard,
    Gateway,
    Launcher,
    Cipher,
}

impl Component {
    /// The order the settings show them in.
    pub const SHOWN: [Self; 4] = [Self::Launcher, Self::Gateway, Self::Wizard, Self::Cipher];

    pub fn id(self) -> &'static str {
        match self {
            Self::Wizard => "wizard",
            Self::Gateway => "gateway",
            Self::Launcher => "launcher",
            Self::Cipher => "cipher",
        }
    }

    /// Configured repository or a sibling repository under the launcher owner.
    pub fn repository(self) -> String {
        let launcher = std::env::var("NAS_LAUNCHER_REPOSITORY").unwrap_or_default();
        let (variable, name) = match self {
            Self::Launcher => return launcher,
            Self::Gateway => ("NAS_GATEWAY_REPOSITORY", "nas-gateway"),
            Self::Wizard => ("NAS_WIZARD_REPOSITORY", "nas-wizard"),
            Self::Cipher => ("NAS_CIPHER_REPOSITORY", "nas-cipher"),
        };
        std::env::var(variable)
            .ok()
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| sibling(&launcher, name))
    }

    fn asset(self) -> String {
        let (variable, default) = match self {
            Self::Launcher => ("NAS_LAUNCHER_ASSET", "nas-os-{version}-linux-x64.tar.gz"),
            Self::Gateway => (
                "NAS_GATEWAY_ASSET",
                "nas-gateway-{version}-linux-x64.tar.gz",
            ),
            Self::Wizard => ("NAS_WIZARD_ASSET", "nas-wizard-{version}-linux-x64.tar.gz"),
            Self::Cipher => ("NAS_CIPHER_ASSET", "nas-cipher-{version}-linux-x64.tar.gz"),
        };
        std::env::var(variable).unwrap_or_else(|_| default.to_owned())
    }

    /// Staged component release path consumed by the privileged update installer.
    pub fn archive(self) -> String {
        format!("{}-update.tar", self.id())
    }

    /// The program that says the version installed on the machine.
    fn binary(self) -> Option<PathBuf> {
        let (variable, default) = match self {
            Self::Launcher => return None,
            Self::Gateway => ("NAS_GATEWAY_BINARY", "/usr/local/bin/nas-os-gateway"),
            Self::Wizard => (
                "NAS_WIZARD_BINARY",
                "/usr/local/lib/nas-wizard/wizard/bin/nas-wizard",
            ),
            Self::Cipher => ("NAS_CIPHER_BINARY", "/usr/local/bin/nas-cipher"),
        };
        Some(utils::env_path(variable, default))
    }

    /// Installed component state with an optional known version.
    pub async fn installed(self) -> Option<Option<String>> {
        let Some(binary) = self.binary() else {
            return Some(Some(env!("CARGO_PKG_VERSION").to_owned()));
        };
        if !tokio::fs::try_exists(&binary).await.unwrap_or(false) {
            return None;
        }
        let output = tokio::time::timeout(
            VERSION_TIMEOUT,
            Command::new(&binary)
                .arg("--version")
                .kill_on_drop(true)
                .output(),
        )
        .await;
        Some(match output {
            Ok(Ok(output)) if output.status.success() => {
                version_in(&String::from_utf8_lossy(&output.stdout))
            }
            _ => None,
        })
    }
}

/// The version a program printed, alone or after its name as the engine prints it.
pub fn version_in(printed: &str) -> Option<String> {
    let version = printed.split_whitespace().last()?;
    (version.len() <= 64).then(|| version.to_owned())
}

/// `owner/nas-gateway` beside `owner/nas-launcher`; nothing without the launcher's.
pub fn sibling(launcher: &str, name: &str) -> String {
    launcher
        .split_once('/')
        .map(|(owner, _)| format!("{owner}/{name}"))
        .unwrap_or_default()
}

/// One component as the settings show it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ComponentUpdate {
    pub component: Component,
    /// The version installed, when the component can say it.
    pub current_version: Option<String>,
    /// A newer release, found by the last check.
    pub available_version: Option<String>,
    pub repository: String,
}

/// The components installed on the NAS and their updates.
#[derive(Clone, Debug, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct NasUpdates {
    pub components: Vec<ComponentUpdate>,
    pub token_configured: bool,
    /// An update is being installed or checked after its restart.
    pub updating: bool,
    /// When the repositories were last asked for new releases, in milliseconds.
    pub checked_at: Option<i64>,
}

/// When the NAS last looked for updates, kept across restarts.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Checks {
    /// The repositories of the components.
    pub components: Option<i64>,
    /// The package index of the system.
    pub packages: Option<i64>,
    /// The last automatic check, which reads both.
    pub automatic: Option<i64>,
}

pub async fn checks(db: &SqlitePool) -> Checks {
    settings::read(db, Section::Updates)
        .await
        .unwrap_or_default()
}

/// Records now as the time of the check `part` picks.
pub async fn record_check(db: &SqlitePool, part: fn(&mut Checks) -> &mut Option<i64>) {
    let mut done = checks(db).await;
    *part(&mut done) = Some(now_ms());
    if let Err(failure) = settings::write(db, Section::Updates, &done).await {
        eprintln!("the time of the update check was not saved: {}", failure.1);
    }
}

pub fn provider() -> Provider {
    match std::env::var("NAS_LAUNCHER_PROVIDER").as_deref() {
        Ok("gitlab") => Provider::Gitlab,
        _ => Provider::Github,
    }
}

/// The installed components, in the order the settings show them.
async fn installed() -> Vec<(Component, Option<String>)> {
    let mut found = Vec::new();
    for component in Component::SHOWN {
        if let Some(version) = component.installed().await {
            found.push((component, version));
        }
    }
    found
}

pub async fn state(db: &SqlitePool, session: &SessionData) -> NasUpdates {
    let available = &session.apps.available_updates;
    NasUpdates {
        components: installed()
            .await
            .into_iter()
            .map(|(component, current_version)| ComponentUpdate {
                component,
                // A component updated on its own, the engine, stops offering the release it installed.
                available_version: available
                    .get(&component)
                    .filter(|version| is_update(version, current_version.as_deref()))
                    .cloned(),
                current_version,
                repository: component.repository(),
            })
            .collect(),
        token_configured: credentials::launcher().await.is_some(),
        updating: update_running().await,
        checked_at: checks(db).await.components,
    }
}

/// The mail event of a newer release of a component, one for each release.
fn available_notice(component: Component, version: &str, current: Option<&str>) -> Notice {
    let current = current.unwrap_or("-");
    if component == Component::Launcher {
        return Notice::new(
            "launcherUpdateAvailable",
            "Launcher update available",
            format!(
                "A new launcher version is available ({version}). It can be installed from Settings > Updates."
            ),
        )
        .with("version", version)
        .with("current", current);
    }
    if component == Component::Cipher {
        return Notice::new(
            "cipherUpdateAvailable",
            "Encryption engine update available",
            format!(
                "A new version of the encryption engine is available ({version}). It can be installed from Settings > Updates."
            ),
        )
        .with("version", version)
        .with("current", current);
    }
    Notice::new(
        "componentUpdateAvailable",
        "NAS update available",
        format!(
            "A new version of the {} is available ({version}). It can be installed from Settings > Updates.",
            component.id()
        ),
    )
    .with("component", component.id())
    .with("version", version)
    .with("current", current)
}

/// The newer release of each component, with the version installed when it is known.
pub type NewReleases = BTreeMap<Component, (String, Option<String>)>;

/// The one notification of the newer releases of the components, whatever their number.
pub fn updates_notice(found: &NewReleases) -> Notice {
    let components = found
        .iter()
        .map(|(component, (version, _))| format!("{} {version}", component.id()))
        .collect::<Vec<_>>()
        .join(", ");
    Notice::new(
        "nasUpdatesAvailable",
        "NAS updates available",
        "New versions of the NAS components can be installed from Settings > Updates.",
    )
    .with("count", found.len().to_string())
    .with("components", components)
}

/// Checks whether a release should replace the installed component, including unknown versions.
pub fn is_update(latest: &str, current: Option<&str>) -> bool {
    current.is_none_or(|current| forge::is_newer(latest, current))
}

/// Queries available releases for installed components. The launcher repository is required.
pub async fn find() -> Result<NewReleases, ApiFailure> {
    if Component::Launcher.repository().is_empty() {
        return Err(ApiFailure::unavailable(
            "No repository is configured for the launcher.",
        ));
    }
    if !utils::is_real(Mode::Packages) {
        return Err(ApiFailure::unavailable(
            "Package operations are not available on this installation.",
        ));
    }

    let token = credentials::launcher().await;
    let mut found = BTreeMap::new();
    for (component, current) in installed().await {
        let repository = component.repository();
        if repository.is_empty() {
            continue;
        }
        match forge::latest(provider(), &repository, token.as_deref()).await {
            Ok(release) if is_update(&release.version, current.as_deref()) => {
                found.insert(component, (release.version, current));
            }
            Ok(_) => {}
            Err(reason) if component == Component::Launcher => {
                return Err(ApiFailure::unavailable(reason));
            }
            Err(reason) => eprintln!("no update read for the {}: {reason}", component.id()),
        }
    }
    Ok(found)
}

/// Offers the releases a check found and mails those not known yet. Says whether there were some.
pub async fn keep(db: &SqlitePool, session: &Session, found: &NewReleases) -> bool {
    let releases = found
        .iter()
        .map(|(component, (version, _))| (*component, version.clone()))
        .collect();
    let known = std::mem::replace(
        &mut session.0.write().await.apps.available_updates,
        releases,
    );
    let mut fresh = false;
    for (component, (version, current)) in found {
        if known.get(component) != Some(version) {
            fresh = true;
            mail_events::forward(&available_notice(*component, version, current.as_deref()));
        }
    }
    record_check(db, |checks| &mut checks.components).await;
    fresh
}

/// The check asked from the settings. The session is held only once the repositories answered.
pub async fn check(db: &SqlitePool, session: &Session) -> Result<NasUpdates, ApiFailure> {
    let found = find().await?;
    if keep(db, session, &found).await {
        let notice = updates_notice(&found);
        notifications::announce(db, "nas-system-settings", Tone::Info, notice).await;
    }
    Ok(state(db, &*session.0.read().await).await)
}

/// Downloads every available update and hands them over to the unit that installs them together.
pub async fn install_updates(
    db: &SqlitePool,
    session: &mut SessionData,
) -> Result<String, ApiFailure> {
    let plan: Vec<(Component, String)> = state(db, session)
        .await
        .components
        .into_iter()
        .filter_map(|update| Some((update.component, update.available_version?)))
        .collect();
    if plan.is_empty() {
        return Err(ApiFailure::bad("no update available"));
    }
    if !utils::is_real(Mode::Packages) {
        return Err(ApiFailure::unavailable(
            "Package operations are not available on this installation.",
        ));
    }

    let task = "nas-update".to_owned();
    tasks::register(
        db,
        NewTask {
            id: task.clone(),
            source: "nas-system-settings".into(),
            name: "NAS update".into(),
            detail: "downloading".into(),
            progress: None,
            pausable: false,
            cancellable: false,
        },
    )
    .await?;

    let pool = db.clone();
    let running = task.clone();
    tokio::spawn(async move {
        let outcome = fetch_and_hand_over(&pool, &running, &plan).await;
        let (state, detail) = match &outcome {
            Ok(()) => (TaskState::Done, "installing".to_owned()),
            Err(reason) => (TaskState::Failed, reason.clone()),
        };
        let _ = tasks::update(
            &pool,
            &running,
            TaskUpdate {
                detail: Some(detail),
                progress: Some(outcome.is_ok().then_some(100)),
                state: Some(state),
                ..TaskUpdate::default()
            },
        )
        .await;
    });
    Ok(task)
}

/// Downloads a component release and verifies its published checksum before installation.
pub async fn download(component: Component, version: &str) -> Result<PathBuf, String> {
    let token = credentials::launcher().await;
    let release = forge::latest(provider(), &component.repository(), token.as_deref()).await?;
    let wanted = component.asset().replace("{version}", &release.version);
    let asset = release
        .asset(&wanted)
        .ok_or_else(|| format!("the release {version} has no asset {wanted}"))?;
    let target =
        database::beside(&component.archive()).ok_or("no state directory for the update")?;
    forge::download(&asset.url, &target, token.as_deref()).await?;
    let published = release.asset(&format!("{wanted}.sha256")).ok_or_else(|| {
        format!(
            "the release of the {} published no checksum, and the NAS will not install it without one",
            component.id()
        )
    })?;
    if let Err(reason) =
        crate::services::packages::verify_against(published, &target, token.as_deref()).await
    {
        let _ = tokio::fs::remove_file(&target).await;
        return Err(reason);
    }
    Ok(target)
}

async fn fetch_and_hand_over(
    db: &SqlitePool,
    task: &str,
    plan: &[(Component, String)],
) -> Result<(), String> {
    // Removes stale archives so only components from the current update can be installed.
    for component in Component::SHOWN {
        if let Some(stale) = database::beside(&component.archive()) {
            let _ = tokio::fs::remove_file(stale).await;
        }
    }
    let share = 90 / u8::try_from(plan.len()).unwrap_or(1).max(1);
    for (index, (component, version)) in plan.iter().enumerate() {
        let _ = tasks::update(
            db,
            task,
            TaskUpdate {
                detail: Some(format!("downloading-{}", component.id())),
                progress: Some(Some(share * u8::try_from(index).unwrap_or(0))),
                ..TaskUpdate::default()
            },
        )
        .await;
        download(*component, version).await?;
    }
    if plan
        .iter()
        .any(|(component, _)| *component == Component::Cipher)
    {
        let _ = tasks::update(
            db,
            task,
            TaskUpdate {
                detail: Some("installingCipher".to_owned()),
                ..TaskUpdate::default()
            },
        )
        .await;
        crate::apps::services::cipher::update_installed().await?;
    }
    if plan
        .iter()
        .all(|(component, _)| *component == Component::Cipher)
    {
        return Ok(());
    }
    utils::systemctl(&["start", "--no-block", UPDATE_UNIT], COMMAND_TIMEOUT).await
}

/// What made an update fail, as one of the words the notification catalogue translates, from the
/// reason the helper wrote. The first part of the reason decides, the parts after it only follow.
pub fn cause(reason: &str) -> &'static str {
    let first = reason
        .strip_prefix("after the restart ")
        .unwrap_or(reason)
        .split(", ")
        .next()
        .unwrap_or_default();
    let has = |words: &str| first.contains(words);
    if has("installer of the") {
        "updateInstaller"
    } else if has("launcher does not answer") {
        "updateLauncher"
    } else if has("gateway does not answer") {
        "updateGateway"
    } else if has("lost its address") || has("default route") {
        "updateNetwork"
    } else if has("firewall") {
        "updateFirewall"
    } else if has("no longer reaches") {
        "updateInternet"
    } else if has("cut short") || has("was stopped") {
        "updateInterrupted"
    } else if has("free space") {
        "updateSpace"
    } else if has("back up") || has("backup") {
        "updateBackup"
    } else if has("release") || has("archive") {
        "updateRelease"
    } else if has("not been checked") {
        "updatePending"
    } else if has("did not stop") {
        "updateServices"
    } else {
        "updateOther"
    }
}

/// The cause in the words of the English message.
fn cause_text(cause: &str) -> &'static str {
    match cause {
        "updateInstaller" => "a component failed to install",
        "updateLauncher" => "the launcher does not answer",
        "updateGateway" => "the gateway does not answer",
        "updateNetwork" => "the NAS lost its network address or its link to the router",
        "updateFirewall" => "the base firewall is not active",
        "updateInternet" => "the NAS does not reach the internet",
        "updateInterrupted" => "the installation stopped before the end",
        "updateSpace" => "there is not enough free space for the backup",
        "updateBackup" => "the backup was not created",
        "updateRelease" => "the downloaded package is not valid",
        "updatePending" => "the previous update has not been checked yet",
        "updateServices" => "the NAS services did not stop",
        _ => "the reason is in the details of the notification",
    }
}

/// When an update failed, after the restart or while it installed.
fn stage(reason: &str) -> (&'static str, &'static str) {
    if reason.starts_with("after the restart") {
        ("updateAfterRestart", "after the restart")
    } else {
        ("updateDuringInstall", "during the installation")
    }
}

pub fn outcome(status: &str, version: &str) -> (Notice, Tone) {
    let (step, reason) = status.split_once(' ').unwrap_or((status, ""));
    let cause = cause(reason);
    let because = cause_text(cause);
    let (stage, when) = stage(reason);
    let (notice, tone) = match step {
        // An update of the launcher alone, or one written by an older helper, which names nothing.
        "done" if reason.is_empty() || reason == "launcher" => (
            Notice::new(
                "launcherUpdated",
                "Launcher updated",
                format!("The launcher was updated to the latest version ({version})."),
            ),
            Tone::Success,
        ),
        "done" => {
            let components = reason.split_whitespace().collect::<Vec<_>>().join(", ");
            (
                Notice::new(
                    "nasUpdated",
                    "NAS updated",
                    format!(
                        "The NAS was updated ({components}). Running launcher version ({version})."
                    ),
                )
                .with("components", components),
                Tone::Success,
            )
        }
        "rolled-back" => (
            Notice::new(
                "launcherRolledBack",
                "Launcher update rolled back",
                format!(
                    "Update failed {when}, {because}. The previous version was restored ({version})."
                ),
            )
            .with("stage", stage)
            .with("cause", cause),
            Tone::Error,
        ),
        "rollback-failed" => (
            Notice::new(
                "launcherRollbackFailed",
                "Launcher update not restored",
                format!(
                    "Update failed {when}, {because}. The previous version was not fully restored, the NAS needs a check from its console."
                ),
            )
            .with("stage", stage)
            .with("cause", cause),
            Tone::Error,
        ),
        "failed" => (
            Notice::new(
                "launcherUpdateFailed",
                "Launcher update failed",
                format!("Update not started, {because}. No changes applied."),
            )
            .with("cause", cause),
            Tone::Error,
        ),
        _ => (
            Notice::new(
                "launcherUpdateInterrupted",
                "Launcher update interrupted",
                format!("Update interrupted during the {step} step. Running version ({version})."),
            )
            .with("step", step),
            Tone::Warning,
        ),
    };
    (notice.with("version", version).with("reason", reason), tone)
}

/// Polling interval and retry count for updates still active during launcher startup.
const SETTLE_EVERY: Duration = Duration::from_secs(3);
const SETTLE_TRIES: u32 = 200;

/// Terminal update steps distinguished from active or interrupted work.
fn finished(status: &str) -> bool {
    let step = status.split_once(' ').map_or(status, |(step, _)| step);
    matches!(step, "done" | "rolled-back" | "rollback-failed" | "failed")
}

/// The unit whose journal tells how the update ended, the check after the restart when it was
/// the one that put the previous version back.
fn journal_of(status: &str) -> &'static str {
    let reason = status.split_once(' ').map_or("", |(_, reason)| reason);
    if reason.starts_with("after the restart") || reason.starts_with("the update was cut short") {
        VERIFY_UNIT
    } else {
        UPDATE_UNIT
    }
}

/// Whether an update is under way. The unit that installs is a oneshot, `activating` for as long as
/// it works, and the check stays enabled from before the installation to the end of its own work.
async fn update_running() -> bool {
    if !utils::is_real(Mode::Packages) {
        return false;
    }
    let timeout = Duration::from_secs(5);
    let states = utils::systemctl_output(
        &[
            "show",
            "--property=ActiveState",
            "--value",
            UPDATE_UNIT,
            VERIFY_UNIT,
        ],
        timeout,
    )
    .await
    .unwrap_or_default();
    in_progress(&states)
        || utils::systemctl(&["is-enabled", "--quiet", VERIFY_UNIT], timeout)
            .await
            .is_ok()
}

/// Whether one of the states printed by `systemctl show` belongs to a unit at work.
fn in_progress(states: &str) -> bool {
    states
        .lines()
        .any(|state| matches!(state.trim(), "activating" | "active" | "deactivating"))
}

/// Reports the last completed update after its unit exits, preserving active update state.
pub async fn report_previous(db: &SqlitePool) {
    let Some(path) = database::beside("launcher-update.status") else {
        return;
    };
    let db = db.clone();
    tokio::spawn(async move {
        settle(&db, &path, SETTLE_EVERY, SETTLE_TRIES, update_running).await;
    });
}

/// Waits, `every` at a time and `tries` times at most, while `running` says the update is still
/// going, then records how it ended and removes the status.
pub async fn settle<F, Running>(
    db: &SqlitePool,
    path: &std::path::Path,
    every: Duration,
    tries: u32,
    running: F,
) where
    F: Fn() -> Running,
    Running: std::future::Future<Output = bool>,
{
    for attempt in 0..=tries {
        let Ok(status) = tokio::fs::read_to_string(path).await else {
            return;
        };
        let status = status.trim().to_owned();
        if !finished(&status) && attempt < tries && running().await {
            tokio::time::sleep(every).await;
            continue;
        }
        let _ = tokio::fs::remove_file(path).await;
        let (mut notice, tone) = outcome(&status, env!("CARGO_PKG_VERSION"));
        if matches!(tone, Tone::Error | Tone::Warning) {
            notice = notice
                .detail("update", &status, Some(journal_of(&status)))
                .await;
        }
        mail_events::forward(&notice);
        notifications::record(db, "nas-system-settings", tone, notice).await;
        return;
    }
}

#[cfg(test)]
#[path = "../../../../tests/apps/services/nas_system_settings/updates.rs"]
mod tests;
