//! Factory reset, which starts the setup wizard again, and removal of the whole NAS. Both keep the
//! data disks. The gateway confirms the password of the account, then a root unit does the work and
//! stops the launcher on its way. `nas-os-reset.service` runs `factory-reset.sh`, and
//! `nas-os-removal.service` the `uninstall.sh` installed with the wizard.

use crate::{
    http::error::ApiFailure,
    services::{
        database,
        packages::{credentials, forge},
    },
    utils::{self, Mode},
};

use super::updates::{self, Component};
use serde::Serialize;
use std::{os::unix::fs::PermissionsExt, path::PathBuf, time::Duration};
use tokio::{sync::Mutex, task::JoinHandle};

const COMMAND_TIMEOUT: Duration = Duration::from_secs(10);
/// How long a confirmed reset waits for the download of a newer wizard before it goes without.
const DOWNLOAD_WAIT: Duration = Duration::from_secs(5);
/// Operations neither may interrupt, each other included. Keep in step with factory-reset.sh and
/// uninstall.sh of the wizard, which goes on as `nas-os-uninstall.service`.
const BUSY_UNITS: [&str; 12] = [
    "nas-os-reset.service",
    "nas-os-removal.service",
    "nas-os-uninstall.service",
    "nas-os-update.service",
    "nas-os-update-verify.service",
    "nas-os-apt@*.service",
    "nas-os-app-packages@*.service",
    "nas-os-storage-initialize.service",
    "nas-os-storage-rename.service",
    "nas-os-storage-eject.service",
    "nas-os-storage-crypt@*.service",
    "nas-os-cipher@*.service",
];

/// The download of a newer wizard, started once when the reset is first shown.
static PREPARING: Mutex<Option<JoinHandle<()>>> = Mutex::const_new(None);
/// What was asked for and the run of its unit before the request, so an older failure is not taken
/// for its answer.
static REQUESTED: Mutex<Option<(Action, String)>> = Mutex::const_new(None);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    /// Back to the setup wizard.
    Reset,
    /// Back to the machine of before the NAS.
    Removal,
}

impl Action {
    pub fn unit(self) -> &'static str {
        match self {
            Self::Reset => "nas-os-reset.service",
            Self::Removal => "nas-os-removal.service",
        }
    }

    fn mode(self) -> Mode {
        match self {
            Self::Reset => Mode::Reset,
            Self::Removal => Mode::Removal,
        }
    }

    /// The scripts of the wizard it runs.
    fn helpers(self) -> &'static [&'static str] {
        const RESTORE: &str = "packages/os_configuration/scripts/uninstall.sh";
        match self {
            Self::Reset => &[RESTORE],
            Self::Removal => &[RESTORE, "packages/uninstall.sh"],
        }
    }
}

/// Why the NAS cannot be reset or removed here.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub enum ResetBlock {
    /// Its switch, `NAS_RESET_MODE` or `NAS_REMOVAL_MODE`, is not `real`.
    Disabled,
    /// The wizard and its scripts are not on the machine, or are too old
    NoWizard,
    /// The state from before the installation was never saved
    NoOriginalState,
}

impl ResetBlock {
    fn explain(self) -> &'static str {
        match self {
            Self::Disabled => "This operation is not available on this installation.",
            Self::NoWizard => {
                "The wizard is not installed on this machine. Run install.sh from its package once."
            }
            Self::NoOriginalState => {
                "The original system configuration was not saved, so it cannot be restored."
            }
        }
    }
}

/// Whether the NAS can be reset or removed here, why not when it cannot, and how a request goes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ResetState {
    pub available: bool,
    pub reason: Option<ResetBlock>,
    /// The unit is running.
    pub running: bool,
    /// The run this launcher started stopped before it removed anything, the journal of the unit
    /// says why.
    pub failed: bool,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct UnitRun {
    pub active: String,
    pub result: String,
    pub invocation: String,
}

impl UnitRun {
    /// Reads `systemctl show` in its `key=value` form, which lists properties in its own order.
    pub fn parse(listing: &str) -> Self {
        let mut run = Self::default();
        for (key, value) in listing.lines().filter_map(|line| line.split_once('=')) {
            let value = value.trim().to_owned();
            match key {
                "ActiveState" => run.active = value,
                "Result" => run.result = value,
                "InvocationID" => run.invocation = value,
                _ => {}
            }
        }
        run
    }

    pub fn running(&self) -> bool {
        matches!(
            self.active.as_str(),
            "active" | "activating" | "deactivating" | "reloading"
        )
    }

    /// Failed after the run seen as `requested`, the one before this launcher started the unit.
    pub fn failed_since(&self, requested: Option<&str>) -> bool {
        requested.is_some_and(|before| self.invocation != before)
            && !self.running()
            && (self.active == "failed" || !matches!(self.result.as_str(), "" | "success"))
    }
}

fn wizard_unit() -> PathBuf {
    utils::env_path("NAS_WIZARD_UNIT", "/etc/systemd/system/nas-wizard.service")
}

pub fn availability(real: bool, wizard_installed: bool, original_saved: bool) -> ResetState {
    let reason = if !real {
        Some(ResetBlock::Disabled)
    } else if !wizard_installed {
        Some(ResetBlock::NoWizard)
    } else if !original_saved {
        Some(ResetBlock::NoOriginalState)
    } else {
        None
    };
    ResetState {
        available: reason.is_none(),
        reason,
        running: false,
        failed: false,
    }
}

async fn executable(path: PathBuf) -> bool {
    tokio::fs::metadata(path)
        .await
        .is_ok_and(|file| file.is_file() && file.permissions().mode() & 0o111 != 0)
}

pub async fn state(action: Action) -> ResetState {
    let unit_installed = tokio::fs::metadata(wizard_unit())
        .await
        .is_ok_and(|unit| unit.is_file());
    let home = utils::env_path("NAS_WIZARD_HOME", "/usr/local/lib/nas-wizard");
    let mut installed = unit_installed && executable(home.join("wizard/bin/nas-wizard")).await;
    for helper in action.helpers() {
        installed = installed && executable(home.join(helper)).await;
    }
    let configuration = utils::env_path("NAS_CONFIGURATION_STATE", "/var/lib/nas-os-configuration");
    let original_saved = tokio::fs::metadata(configuration.join("original-ready"))
        .await
        .is_ok_and(|marker| marker.is_file());
    let mut state = availability(utils::is_real(action.mode()), installed, original_saved);
    if state.available {
        if action == Action::Reset {
            prepare_in_background().await;
        }
        if let Some(run) = unit_run(action).await {
            let requested = REQUESTED.lock().await;
            let before = requested.as_ref().filter(|(asked, _)| *asked == action);
            state.running = run.running();
            state.failed = run.failed_since(before.map(|(_, run)| run.as_str()));
        }
    }
    state
}

async fn unit_run(action: Action) -> Option<UnitRun> {
    let listing = utils::systemctl_output(
        &[
            "show",
            "--property=ActiveState,Result,InvocationID",
            action.unit(),
        ],
        COMMAND_TIMEOUT,
    )
    .await
    .ok()?;
    Some(UnitRun::parse(&listing))
}

/// An update still to be checked would put the previous version back in the middle of the work.
async fn update_pending() -> bool {
    match database::beside("update-verify/pending") {
        Some(marker) => tokio::fs::try_exists(marker).await.unwrap_or(false),
        None => false,
    }
}

pub async fn start(action: Action) -> Result<ResetState, ApiFailure> {
    let current = state(action).await;
    if let Some(reason) = current.reason {
        return Err(ApiFailure::unavailable(reason.explain()));
    }
    let mut listing = vec![
        "list-units",
        "--plain",
        "--no-legend",
        "--state=active,activating,deactivating,reloading",
    ];
    listing.extend(BUSY_UNITS);
    let busy = utils::systemctl_output(&listing, COMMAND_TIMEOUT)
        .await
        .map_err(|reason| {
            ApiFailure::unavailable(format!("cannot check active NAS operations ({reason})"))
        })?;
    if !busy.trim().is_empty() {
        return Err(ApiFailure::unavailable(
            "Wait for the end of NAS updates, package installations and disk operations.",
        ));
    }
    if update_pending().await {
        return Err(ApiFailure::unavailable(
            "An update waits for its check after the restart. Restart the NAS first.",
        ));
    }
    if action == Action::Reset {
        finish_download().await;
    }
    let before = unit_run(action).await.unwrap_or_default().invocation;
    *REQUESTED.lock().await = Some((action, before));
    // Queues the helper without waiting because it stops the requesting launcher.
    utils::systemctl(&["start", "--no-block", action.unit()], COMMAND_TIMEOUT)
        .await
        .map_err(|reason| {
            ApiFailure::unavailable(format!("the operation did not start ({reason})"))
        })?;
    Ok(current)
}

/// Starts the download of a newer wizard once, so a confirmed reset rarely has to wait for it.
async fn prepare_in_background() {
    let mut preparing = PREPARING.lock().await;
    if preparing.is_none() {
        *preparing = Some(tokio::spawn(prepare_wizard()));
    }
}

/// Waits a few seconds for the download, then drops it, so the reset never finds half an archive.
async fn finish_download() {
    let mut preparing = PREPARING.lock().await;
    let Some(download) = preparing.as_mut() else {
        return;
    };
    if download.is_finished()
        || tokio::time::timeout(DOWNLOAD_WAIT, &mut *download)
            .await
            .is_ok()
    {
        return;
    }
    download.abort();
    let _ = (&mut *download).await;
    if let Some(archive) = database::beside(&Component::Wizard.archive()) {
        let _ = tokio::fs::remove_file(archive).await;
    }
    eprintln!("the newer wizard was still downloading, the reset uses the one installed");
}

async fn prepare_wizard() {
    if !utils::is_real(Mode::Packages) {
        return;
    }
    let Some(current) = Component::Wizard.installed().await else {
        return;
    };
    let repository = Component::Wizard.repository();
    if repository.is_empty() {
        return;
    }
    let token = credentials::launcher().await;
    let provider = updates::provider();
    let newer = match forge::latest(provider, &repository, token.as_deref()).await {
        Ok(release) if updates::is_update(&release.version, current.as_deref()) => release.version,
        Ok(_) => return,
        Err(reason) => {
            eprintln!("the wizard is reset as it is: {reason}");
            return;
        }
    };
    if let Err(reason) = updates::download(Component::Wizard, &newer).await {
        eprintln!(
            "the wizard {newer} was not downloaded, the reset uses the one installed: {reason}"
        );
    }
}

#[cfg(test)]
#[path = "../../../../tests/apps/services/nas_system_settings/reset.rs"]
mod tests;
