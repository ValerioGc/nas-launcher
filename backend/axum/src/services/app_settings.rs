//! Settings the applications keep by themselves, carried by the export of the configuration. An
//! application declares the `config` capability with an internal endpoint, where GET answers its
//! settings as a JSON object without secrets and POST takes them back.

use crate::{
    http::error::ApiFailure,
    services::{
        caches::holders_of,
        mail_events::call,
        manifest::{self, Manifest},
        notifications::{self, Notice, Tone},
        settings::{self, Section},
    },
};
use axum::http::Method;
use serde_json::Value;
use sqlx::SqlitePool;
use std::collections::BTreeMap;

pub const CAPABILITY: &str = "config";
/// The most the settings of an application can take, and those of all of them together.
const MAX_BYTES: usize = 1024 * 1024;
const MAX_APPS: usize = 64;

/// Settings by the identifier of their application.
pub type AppSettings = BTreeMap<String, Value>;

/// Keeps one reader and writer at a time on the settings waiting for their application.
static WAITING: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// The installed applications that give their settings.
pub async fn holders() -> Vec<String> {
    holders_of(&manifest::all().await, CAPABILITY)
        .into_iter()
        .map(|(app, _)| app.id.clone())
        .collect()
}

async fn ask(app: &Manifest, method: Method, path: &str, body: Vec<u8>) -> Result<Vec<u8>, String> {
    let (status, answer) = call(app, method, path, body).await?;
    if !status.is_success() {
        return Err(format!("{} answered {status}", app.id));
    }
    Ok(answer.to_vec())
}

pub async fn export(wanted: &[&str]) -> Result<AppSettings, ApiFailure> {
    let manifests = manifest::all().await;
    let mut found = AppSettings::new();
    for (app, endpoint) in holders_of(&manifests, CAPABILITY) {
        if !wanted.contains(&app.id.as_str()) {
            continue;
        }
        let answer = ask(app, Method::GET, endpoint, Vec::new())
            .await
            .map_err(ApiFailure::unavailable)?;
        let value = serde_json::from_slice::<Value>(&answer)
            .ok()
            .filter(|value| value.is_object() && answer.len() <= MAX_BYTES)
            .ok_or_else(|| {
                ApiFailure::unavailable(format!("{} gave settings that cannot be read", app.id))
            })?;
        found.insert(app.id.clone(), value);
    }
    validate(&found)?;
    Ok(found)
}

pub fn validate(settings: &AppSettings) -> Result<(), ApiFailure> {
    let bytes: usize = settings.values().map(|value| value.to_string().len()).sum();
    if settings.len() > MAX_APPS
        || bytes > MAX_BYTES
        || !settings
            .iter()
            .all(|(id, value)| manifest::is_identifier(id) && value.is_object())
    {
        return Err(ApiFailure::bad("invalid application settings"));
    }
    Ok(())
}

async fn not_applied(db: &SqlitePool, id: &str, reason: &str) {
    eprintln!("the settings of {id} were not imported: {reason}");
    notifications::record(
        db,
        "nas-system-settings",
        Tone::Warning,
        Notice::new(
            "configAppSettingsFailed",
            "Application settings not imported",
            format!("The settings of {id} in the configuration were not applied."),
        )
        .with("app", id),
    )
    .await;
}

/// Gives each application its settings. One that cannot take them leaves a notification.
pub async fn deliver(db: &SqlitePool, settings: AppSettings) {
    let manifests = manifest::all().await;
    let present = holders_of(&manifests, CAPABILITY);
    for (id, value) in settings {
        let taken = match present.iter().find(|(app, _)| app.id == id) {
            Some((app, endpoint)) => {
                ask(app, Method::POST, endpoint, value.to_string().into_bytes())
                    .await
                    .map(|_| ())
            }
            None => Err("the application is not installed or keeps none".to_owned()),
        };
        if let Err(reason) = taken {
            not_applied(db, &id, &reason).await;
        }
    }
}

/// Keeps the settings of applications about to be installed, in place of those kept before.
pub async fn wait(db: &SqlitePool, settings: &AppSettings) -> Result<(), ApiFailure> {
    let _turn = WAITING.lock().await;
    settings::write(db, Section::WaitingAppSettings, settings).await
}

/// Gives an application just installed the settings that waited for it.
pub async fn installed(db: &SqlitePool, id: &str) {
    let settings = {
        let _turn = WAITING.lock().await;
        let Ok(mut waiting) = settings::read::<AppSettings>(db, Section::WaitingAppSettings).await
        else {
            return;
        };
        let Some(value) = waiting.remove(id) else {
            return;
        };
        if let Err(failure) = settings::write(db, Section::WaitingAppSettings, &waiting).await {
            eprintln!("the settings waiting for {id} were kept: {}", failure.1);
        }
        AppSettings::from([(id.to_owned(), value)])
    };
    deliver(db, settings).await;
}

#[cfg(test)]
#[path = "../../tests/services/app_settings.rs"]
mod tests;
