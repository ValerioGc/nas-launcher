//! Ports of Syncthing for the applications with `network:sync`. An application reports its active
//! sync, and a root helper opens the fixed ports in the `nas_sync` set of the firewall.

use crate::{
    http::error::ApiFailure,
    services::{
        database,
        manifest::{self, Manifest},
    },
    utils::{self, Mode},
};
use std::{
    future::Future,
    path::{Path, PathBuf},
    time::Duration,
};

static APPLY: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

const UNIT: &str = "nas-os-sync-ports.service";
const COMMAND_TIMEOUT: Duration = Duration::from_secs(30);

pub fn may_sync(manifest: &Manifest) -> bool {
    manifest.network.iter().any(|kind| kind == "sync")
}

fn requests_directory() -> Option<PathBuf> {
    database::beside("sync-ports")
}

async fn run() -> Result<(), ApiFailure> {
    utils::systemctl(&["start", UNIT], COMMAND_TIMEOUT)
        .await
        .map_err(|reason| {
            ApiFailure::unavailable(format!("the sync ports were not applied: {reason}"))
        })
}

pub async fn declare(id: &str, active: bool) -> Result<(), ApiFailure> {
    if !manifest::read(id).await.is_some_and(|app| may_sync(&app)) {
        return Err(ApiFailure::forbidden(format!(
            "{id} does not declare network:sync in its manifest"
        )));
    }
    if !utils::is_real(Mode::Apps) {
        return Ok(());
    }
    let directory = requests_directory()
        .ok_or_else(|| ApiFailure::unavailable("no state directory for the sync ports"))?;
    apply_request(&directory, id, active, run()).await
}

async fn apply_request(
    directory: &Path,
    id: &str,
    active: bool,
    apply: impl Future<Output = Result<(), ApiFailure>>,
) -> Result<(), ApiFailure> {
    let _guard = APPLY.lock().await;
    let file = directory.join(id);
    // Retries the helper even when a previously failed request has not changed.
    if active {
        tokio::fs::create_dir_all(&directory)
            .await
            .map_err(|error| ApiFailure::unavailable(format!("cannot keep the sync: {error}")))?;
        tokio::fs::write(&file, "on")
            .await
            .map_err(|error| ApiFailure::unavailable(format!("cannot keep the sync: {error}")))?;
    } else {
        match tokio::fs::remove_file(&file).await {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => {
                return Err(ApiFailure::unavailable(format!(
                    "cannot close the sync: {error}"
                )))
            }
        }
    }
    apply.await
}

pub async fn sync(manifests: &[Manifest]) {
    if manifests.iter().any(may_sync) {
        refresh().await;
    }
}

pub async fn refresh() {
    if !utils::is_real(Mode::Apps) {
        return;
    }
    if let Err(failure) = run().await {
        eprintln!("<4>{}", failure.1);
    }
}

pub async fn revoke(id: &str) {
    if !utils::is_real(Mode::Apps) || !manifest::is_identifier(id) {
        return;
    }
    let Some(file) = requests_directory().map(|directory| directory.join(id)) else {
        return;
    };
    if tokio::fs::remove_file(&file).await.is_ok() {
        refresh().await;
    }
}

#[cfg(test)]
#[path = "../../tests/services/sync_ports.rs"]
mod tests;
