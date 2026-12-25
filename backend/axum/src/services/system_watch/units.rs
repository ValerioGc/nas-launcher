//! The units of the machine that stopped with an error, and those that keep starting again.

use crate::utils;
use serde::Deserialize;
use std::{collections::HashMap, time::Duration};

const TIMEOUT: Duration = Duration::from_secs(10);
/// The starts between two rounds that make a loop. A single crash is already repaired by systemd.
const LOOP: u32 = 3;
/// The units that restart on their own and never count as failed while they do.
const RESTARTING: [&str; 3] = [
    "nas-app@*.service",
    "nas-os-gateway.service",
    "nas-cipher.service",
];
const KINDS: [&str; 6] = [
    ".service",
    ".mount",
    ".automount",
    ".swap",
    ".socket",
    ".timer",
];
/// The helpers that run for a request. Whoever asked is already told why it failed.
const ON_REQUEST: [&str; 21] = [
    "nas-os-antivirus.service",
    "nas-os-antivirus-lifecycle.service",
    "nas-os-app-packages@",
    "nas-os-app-tokens.service",
    "nas-os-apt@upgrade",
    "nas-os-cipher@",
    "nas-os-cleanup.service",
    "nas-os-hostname.service",
    "nas-os-performance@",
    "nas-os-process@",
    "nas-os-reset.service",
    "nas-os-storage-crypt@",
    "nas-os-storage-eject.service",
    "nas-os-storage-initialize.service",
    "nas-os-storage-rename.service",
    "nas-os-storage-smart.service",
    "nas-os-terminal@",
    "nas-os-token.service",
    "nas-os-update.service",
    "nas-os-update-verify.service",
    "nas-os-wake.service",
];

#[derive(Deserialize)]
struct Listed {
    unit: String,
}

/// The failed units worth a notice, out of the JSON of `systemctl list-units --failed`.
fn parse_failed(text: &str) -> Result<Vec<String>, String> {
    let listed: Vec<Listed> = serde_json::from_str(text.trim())
        .map_err(|error| format!("the failed units were not read: {error}"))?;
    Ok(listed
        .into_iter()
        .map(|entry| entry.unit)
        .filter(|unit| {
            KINDS.iter().any(|kind| unit.ends_with(kind))
                && !ON_REQUEST.iter().any(|known| unit.starts_with(known))
        })
        .collect())
}

pub async fn failed() -> Result<Vec<String>, String> {
    let text = utils::systemctl_output(
        &["list-units", "--failed", "--full", "--output=json"],
        TIMEOUT,
    )
    .await?;
    parse_failed(&text)
}

/// The automatic restarts of every unit, out of the properties of `systemctl show`.
fn parse_restarts(text: &str) -> HashMap<String, u32> {
    text.split("\n\n")
        .filter_map(|block| {
            let field = |name: &str| block.lines().find_map(|line| line.strip_prefix(name));
            Some((field("Id=")?.to_owned(), field("NRestarts=")?.parse().ok()?))
        })
        .collect()
}

pub async fn restarts() -> Result<HashMap<String, u32>, String> {
    let mut arguments = vec!["show", "--property=Id,NRestarts"];
    arguments.extend(RESTARTING);
    let text = utils::systemctl_output(&arguments, TIMEOUT).await?;
    Ok(parse_restarts(&text))
}

/// The units that started again and again since the previous round.
pub fn looping(before: &HashMap<String, u32>, now: &HashMap<String, u32>) -> Vec<String> {
    let mut found: Vec<String> = now
        .iter()
        .filter(|(unit, count)| {
            before
                .get(*unit)
                .is_some_and(|earlier| count.saturating_sub(*earlier) >= LOOP)
        })
        .map(|(unit, _)| unit.clone())
        .collect();
    found.sort();
    found
}

pub async fn is_active(unit: &str) -> bool {
    utils::systemctl(&["is-active", "--quiet", unit], TIMEOUT)
        .await
        .is_ok()
}

/// The identifier the notifications show for a unit: the application, the component of the NAS,
/// or else the unit itself.
pub fn shown(unit: &str) -> &str {
    match unit {
        "nas-os-gateway.service" => "gateway",
        "nas-cipher.service" => "nas-cipher",
        _ => application(unit).unwrap_or(unit),
    }
}

pub fn application(unit: &str) -> Option<&str> {
    unit.strip_prefix("nas-app@")?.strip_suffix(".service")
}

#[cfg(test)]
#[path = "../../../tests/services/system_watch/units.rs"]
mod tests;
