//! Debian packages the applications ask for, among those of [`INSTALLABLE`]. A root helper installs
//! the missing ones and removes those no application needs any more, never a package that was there
//! before.

use crate::{
    services::{database, manifest},
    utils::{self, Mode},
};
use std::{path::PathBuf, time::Duration};

pub const INSTALLABLE: [&str; 7] = [
    "msmtp",
    "clamav",
    "clamav-freshclam",
    "7zip",
    "samba",
    "syncthing",
    "cifs-utils",
];
const COMMAND_TIMEOUT: Duration = Duration::from_secs(15 * 60);

pub fn checked(asked: &[String]) -> Result<Vec<&'static str>, String> {
    let refused: Vec<_> = asked
        .iter()
        .filter(|wanted| !INSTALLABLE.contains(&wanted.as_str()))
        .cloned()
        .collect();
    if !refused.is_empty() {
        return Err(format!(
            "the package asks to install {}, which no application is given",
            refused.join(", ")
        ));
    }
    Ok(INSTALLABLE
        .iter()
        .copied()
        .filter(|name| asked.iter().any(|wanted| wanted == name))
        .collect())
}

fn requests_directory() -> Option<PathBuf> {
    database::beside("app-packages")
}

async fn run(id: &str) -> Result<(), String> {
    let unit = format!("nas-os-app-packages@{id}.service");
    utils::systemctl(&["start", &unit], COMMAND_TIMEOUT)
        .await
        .map_err(|reason| format!("the system packages of {id} were not set up: {reason}"))
}

/// Runs before the application takes its place.
pub async fn install(id: &str, packages: &[&str]) -> Result<(), String> {
    if packages.is_empty() || !utils::is_real(Mode::Apps) || !manifest::is_identifier(id) {
        return Ok(());
    }
    let directory = requests_directory().ok_or("no state directory for the system packages")?;
    tokio::fs::create_dir_all(&directory)
        .await
        .map_err(|error| format!("cannot create {}: {error}", directory.display()))?;
    let text: String = packages.iter().map(|name| format!("{name}\n")).collect();
    let file = directory.join(id);
    tokio::fs::write(&file, text)
        .await
        .map_err(|error| format!("cannot write {}: {error}", file.display()))?;
    run(id).await
}

/// Takes back what a removed application had installed, unless another one still asks for it.
pub async fn remove(id: &str) -> Result<(), String> {
    if !utils::is_real(Mode::Apps) || !manifest::is_identifier(id) {
        return Ok(());
    }
    let Some(file) = requests_directory().map(|directory| directory.join(id)) else {
        return Ok(());
    };
    if tokio::fs::remove_file(&file).await.is_err() {
        return Ok(());
    }
    run(id).await
}

/// Moves the request of an application to the one that took its place, so the packages stay
/// installed and are removed with the new one.
pub async fn hand_over(from: &str, to: &str) {
    if !utils::is_real(Mode::Apps) {
        return;
    }
    let Some(directory) = requests_directory() else {
        return;
    };
    let _ = tokio::fs::rename(directory.join(from), directory.join(to)).await;
}

#[cfg(test)]
#[path = "../../tests/services/system_packages.rs"]
mod tests;
