//! Whether an installed kernel waits for a restart to be used.

use std::path::Path;

const RUNNING: &str = "/proc/sys/kernel/osrelease";
const BOOT: &str = "/boot";
const IMAGE: &str = "vmlinuz-";

/// The numbers of a release in order, and its flavour, such as `amd64` or `cloud-amd64`.
fn parts(release: &str) -> (Vec<u64>, String) {
    let mut numbers = Vec::new();
    let mut flavour = Vec::new();
    for word in release.split(['.', '-', '+', '~']) {
        let digits = word
            .strip_prefix("deb")
            .or_else(|| word.strip_prefix("bpo"))
            .unwrap_or(word);
        match digits.parse() {
            Ok(number) => numbers.push(number),
            Err(_) => flavour.push(word),
        }
    }
    (numbers, flavour.join("-"))
}

/// The newest installed release of the flavour in use, when it is newer than the running one.
pub fn newer(running: &str, installed: &[String]) -> Option<String> {
    let (current, flavour) = parts(running);
    installed
        .iter()
        .map(|release| (parts(release), release))
        .filter(|((numbers, kind), _)| *kind == flavour && *numbers > current)
        .max_by(|(left, _), (right, _)| left.0.cmp(&right.0))
        .map(|(_, release)| release.clone())
}

/// The installed kernel that waits for a restart, if any.
pub async fn waiting() -> Result<Option<String>, String> {
    waiting_in(Path::new(RUNNING), Path::new(BOOT)).await
}

async fn waiting_in(running: &Path, boot: &Path) -> Result<Option<String>, String> {
    let running = tokio::fs::read_to_string(running)
        .await
        .map_err(|error| error.to_string())?;
    let mut entries = tokio::fs::read_dir(boot)
        .await
        .map_err(|error| error.to_string())?;
    let mut installed = Vec::new();
    while let Some(entry) = entries
        .next_entry()
        .await
        .map_err(|error| error.to_string())?
    {
        if let Some(release) = entry.file_name().to_string_lossy().strip_prefix(IMAGE) {
            installed.push(release.to_owned());
        }
    }
    Ok(newer(running.trim(), &installed))
}

#[cfg(test)]
#[path = "../../../tests/services/system_watch/kernel.rs"]
mod tests;
