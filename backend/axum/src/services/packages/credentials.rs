//! The shared token is encrypted in the systemd credential store and passed only to the
//! service. Development builds can read a local token through `NAS_LAUNCHER_TOKEN_PATH`.
//! An application can have a token of its own, `nas-os.app-token.<id>`, used in place of the
//! shared one for its repository. A development copy keeps those in a folder beside the database.

use crate::{
    http::error::ApiFailure,
    services::{database, manifest},
    utils::{self, Mode},
};
use serde::Deserialize;
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    time::Duration,
};
use tokio::io::AsyncWriteExt;

pub const LAUNCHER_CREDENTIAL: &str = "nas-os.launcher-token";
pub const APP_CREDENTIAL: &str = "nas-os.app-token.";

const TOKEN_UNIT: &str = "nas-os-token.service";
const TOKEN_FILE: &str = "launcher-token.new";
const APP_TOKENS_UNIT: &str = "nas-os-app-tokens.service";
const APP_TOKENS_FILE: &str = "app-tokens.new";
const DEVELOPMENT_APP_TOKENS: &str = "app-tokens";
/// The most tokens of applications one request changes.
const MOST_CHANGES: usize = 64;
const COMMAND_TIMEOUT: Duration = Duration::from_secs(20);

async fn token_in(file: PathBuf) -> Option<String> {
    let token = tokio::fs::read_to_string(file).await.ok()?;
    Some(token.trim().to_owned()).filter(|token| !token.is_empty())
}

async fn credential(name: &str) -> Option<String> {
    let directory = std::env::var("CREDENTIALS_DIRECTORY").ok()?;
    token_in(PathBuf::from(directory).join(name)).await
}

pub async fn launcher() -> Option<String> {
    if let Some(token) = credential(LAUNCHER_CREDENTIAL).await {
        return Some(token);
    }
    token_in(PathBuf::from(
        std::env::var("NAS_LAUNCHER_TOKEN_PATH").ok()?,
    ))
    .await
}

/// Where the tokens of the applications are read, the credentials of the service or the folder of a
/// development copy.
fn apps_folder() -> Option<PathBuf> {
    if let Some(directory) = std::env::var_os("CREDENTIALS_DIRECTORY") {
        return Some(PathBuf::from(directory));
    }
    if utils::is_real(Mode::Token) {
        return None;
    }
    database::beside(DEVELOPMENT_APP_TOKENS)
}

pub async fn app_in(folder: &Path, id: &str) -> Option<String> {
    if !manifest::is_identifier(id) {
        return None;
    }
    token_in(folder.join(format!("{APP_CREDENTIAL}{id}"))).await
}

/// The token for the repository of an application, its own or else the shared one.
pub async fn for_app(id: &str) -> Option<String> {
    if let Some(folder) = apps_folder() {
        if let Some(token) = app_in(&folder, id).await {
            return Some(token);
        }
    }
    launcher().await
}

/// The applications that have a token of their own in `folder`.
pub async fn apps_in(folder: &Path) -> Vec<String> {
    let Ok(mut entries) = tokio::fs::read_dir(folder).await else {
        return Vec::new();
    };
    let mut found = Vec::new();
    while let Ok(Some(entry)) = entries.next_entry().await {
        let name = entry.file_name();
        let Some(id) = name
            .to_str()
            .and_then(|name| name.strip_prefix(APP_CREDENTIAL))
        else {
            continue;
        };
        if app_in(folder, id).await.is_some() {
            found.push(id.to_owned());
        }
    }
    found.sort();
    found
}

pub async fn apps() -> Vec<String> {
    match apps_folder() {
        Some(folder) => apps_in(&folder).await,
        None => Vec::new(),
    }
}

/// The tokens to change in one request, a token for each application to set and none for each
/// one to remove. The shared token goes with them when it changes at the same time, so that the
/// launcher restarts once.
#[derive(Debug, Clone, Default, Deserialize, utoipa::ToSchema)]
#[serde(deny_unknown_fields)]
pub struct TokenChanges {
    #[serde(default)]
    pub shared: Option<String>,
    #[serde(default)]
    pub apps: BTreeMap<String, Option<String>>,
}

/// The request file of `launcher-token.sh --apps`, one change a line.
pub fn request(changes: &TokenChanges) -> Result<String, ApiFailure> {
    if changes.apps.len() > MOST_CHANGES {
        return Err(ApiFailure::bad("too many tokens in one request"));
    }
    let mut lines = Vec::new();
    if let Some(token) = &changes.shared {
        validate(token)?;
        lines.push(format!("* {token}"));
    }
    for (id, token) in &changes.apps {
        if !manifest::is_identifier(id) {
            return Err(ApiFailure::bad(format!(
                "not an application identifier: {id}"
            )));
        }
        match token {
            Some(token) => {
                validate(token)?;
                lines.push(format!("{id} {token}"));
            }
            None => lines.push(id.clone()),
        }
    }
    if lines.is_empty() {
        return Err(ApiFailure::bad("no token to change"));
    }
    Ok(lines.join("\n") + "\n")
}

/// Stores the tokens of the applications, and the shared one with them. On the NAS the root unit
/// encrypts them and restarts the launcher, in a development copy they are written at once.
pub async fn store_apps(changes: &TokenChanges) -> Result<(), ApiFailure> {
    let text = request(changes)?;
    if utils::is_real(Mode::Token) {
        let target = database::beside(APP_TOKENS_FILE).ok_or_else(|| {
            ApiFailure::unavailable("The tokens cannot be saved on this installation.")
        })?;
        keep(&target, &text)
            .await
            .map_err(|_| ApiFailure::unavailable("the tokens cannot be written"))?;
        // Queues the helper without waiting because it restarts the requesting launcher.
        if let Err(reason) =
            utils::systemctl(&["start", "--no-block", APP_TOKENS_UNIT], COMMAND_TIMEOUT).await
        {
            let _ = tokio::fs::remove_file(&target).await;
            return Err(ApiFailure::unavailable(reason));
        }
        return Ok(());
    }
    let folder = database::beside(DEVELOPMENT_APP_TOKENS).ok_or_else(|| {
        ApiFailure::unavailable("The tokens cannot be saved on this installation.")
    })?;
    write_apps(&folder, &changes.apps)
        .await
        .map_err(|_| ApiFailure::unavailable("the tokens cannot be written"))?;
    if let Some(token) = &changes.shared {
        store(token).await?;
    }
    Ok(())
}

/// Writes the tokens of a development copy, where no root unit encrypts them.
pub async fn write_apps(
    folder: &Path,
    apps: &BTreeMap<String, Option<String>>,
) -> std::io::Result<()> {
    tokio::fs::create_dir_all(folder).await?;
    for (id, token) in apps {
        let path = folder.join(format!("{APP_CREDENTIAL}{id}"));
        match token {
            Some(token) => keep(&path, token).await?,
            None => match tokio::fs::remove_file(&path).await {
                Err(error) if error.kind() != std::io::ErrorKind::NotFound => return Err(error),
                _ => {}
            },
        }
    }
    Ok(())
}

pub fn validate(token: &str) -> Result<(), ApiFailure> {
    if token.is_empty() || token.len() > 512 || !token.bytes().all(|byte| byte.is_ascii_graphic()) {
        return Err(ApiFailure::bad("that does not look like a token"));
    }
    Ok(())
}

pub async fn store(token: &str) -> Result<(), ApiFailure> {
    validate(token)?;
    let real = utils::is_real(Mode::Token);
    let target = if real {
        database::beside(TOKEN_FILE)
    } else {
        std::env::var_os("NAS_LAUNCHER_TOKEN_PATH").map(PathBuf::from)
    }
    .ok_or_else(|| ApiFailure::unavailable("The token cannot be saved on this installation."))?;

    keep(&target, token)
        .await
        .map_err(|_| ApiFailure::unavailable("the token cannot be written"))?;
    if real {
        // Queues the helper without waiting because it restarts the requesting launcher.
        if let Err(reason) =
            utils::systemctl(&["start", "--no-block", TOKEN_UNIT], COMMAND_TIMEOUT).await
        {
            let _ = tokio::fs::remove_file(&target).await;
            return Err(ApiFailure::unavailable(reason));
        }
    }
    Ok(())
}

pub(crate) async fn keep(path: &Path, token: &str) -> std::io::Result<()> {
    let mut file = tokio::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(path)
        .await?;
    file.write_all(token.as_bytes()).await?;
    file.flush().await
}

#[cfg(test)]
#[path = "../../../tests/services/packages/credentials.rs"]
mod tests;
