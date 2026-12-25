//! Permissions of the applications beyond the systemd sandbox. A manifest asks for entries of
//! [`GRANTABLE`], anything else is refused, and the root helper `apply-app-grants.sh` turns them
//! into a drop-in.

use crate::{
    services::{database, lifecycle, manifest::Manifest},
    utils::{self, Mode},
};
use std::{path::PathBuf, time::Duration};

/// `run:background` lowers the priority of an application with background work.
pub const GRANTABLE: [&str; 7] = [
    "/srv/storage",
    "/proc",
    "/sys",
    "/run/udev",
    "network:smtp",
    "network:sync",
    "run:background",
];
const COMMAND_TIMEOUT: Duration = Duration::from_secs(20);

/// The granted paths, once each and in a fixed order, and the refused ones.
pub fn split(asked: &[String]) -> (Vec<&'static str>, Vec<String>) {
    let granted = GRANTABLE
        .iter()
        .copied()
        .filter(|path| asked.iter().any(|wanted| wanted == path))
        .collect();
    let refused = asked
        .iter()
        .filter(|wanted| !GRANTABLE.contains(&wanted.as_str()))
        .cloned()
        .collect();
    (granted, refused)
}

pub fn checked(asked: &[String]) -> Result<Vec<&'static str>, String> {
    let (granted, refused) = split(asked);
    if refused.is_empty() {
        Ok(granted)
    } else {
        Err(format!(
            "the package asks for {}, which no application is given",
            refused.join(", ")
        ))
    }
}

pub fn request_text(granted: &[&str]) -> String {
    granted.iter().map(|path| format!("{path}\n")).collect()
}

fn requests_directory() -> Option<PathBuf> {
    database::beside("app-grants")
}

fn unit_of(id: &str) -> String {
    format!("nas-os-app-grants@{id}.service")
}

fn dropin_of(id: &str) -> PathBuf {
    utils::env_path("NAS_APP_DROPINS", "/etc/systemd/system")
        .join(format!("nas-app@{id}.service.d"))
        .join("grants.conf")
}

/// A request not applied is tried again.
pub fn in_place(nothing_granted: bool, dropin_exists: bool) -> bool {
    nothing_granted != dropin_exists
}

async fn run(id: &str) -> Result<(), String> {
    utils::systemctl(&["start", &unit_of(id)], COMMAND_TIMEOUT)
        .await
        .map_err(|reason| format!("the grants of {id} were not applied: {reason}"))
}

/// Says whether the drop-in changed, because a running application then needs a restart.
pub async fn apply(id: &str, granted: &[&str]) -> Result<bool, String> {
    if !utils::is_real(Mode::Apps) || !crate::services::manifest::is_identifier(id) {
        return Ok(false);
    }
    let directory = requests_directory().ok_or("no state directory for the grants")?;
    let file = directory.join(id);
    let text = request_text(granted);
    let requested = tokio::fs::read_to_string(&file)
        .await
        .is_ok_and(|current| current == text);
    let written = tokio::fs::try_exists(dropin_of(id)).await.unwrap_or(false);
    if requested && in_place(granted.is_empty(), written) {
        return Ok(false);
    }
    tokio::fs::create_dir_all(&directory)
        .await
        .map_err(|error| format!("cannot create {}: {error}", directory.display()))?;
    tokio::fs::write(&file, text)
        .await
        .map_err(|error| format!("cannot write {}: {error}", file.display()))?;
    if let Err(reason) = run(id).await {
        // Asked again at the next start, instead of looking applied.
        let _ = tokio::fs::remove_file(&file).await;
        return Err(reason);
    }
    Ok(true)
}

pub async fn revoke(id: &str) -> Result<(), String> {
    if !utils::is_real(Mode::Apps) || !crate::services::manifest::is_identifier(id) {
        return Ok(());
    }
    if let Some(directory) = requests_directory() {
        let _ = tokio::fs::remove_file(directory.join(id)).await;
    }
    run(id).await
}

/// Applies the grants again at startup and restarts the running applications that changed.
pub async fn sync(manifests: &[Manifest]) {
    for manifest in manifests {
        let (granted, refused) = split(&manifest.grants_asked());
        if !refused.is_empty() {
            eprintln!(
                "{} asks for {}, which no application is given: not granted",
                manifest.id,
                refused.join(", ")
            );
        }
        match apply(&manifest.id, &granted).await {
            Ok(true) if lifecycle::is_running(&manifest.id).await => {
                let unit = format!("nas-app@{}.service", manifest.id);
                if let Err(reason) =
                    utils::systemctl(&["try-restart", &unit], COMMAND_TIMEOUT).await
                {
                    eprintln!("{unit} keeps its old grants until restarted: {reason}");
                }
            }
            Ok(_) => {}
            Err(reason) => eprintln!("{reason}"),
        }
    }
}

#[cfg(test)]
#[path = "../../tests/services/grants.rs"]
mod tests;
