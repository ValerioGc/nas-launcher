//! The date of the ClamAV signatures on the machine, read from the header of the daily database.
//! The header is 512 bytes of text, `ClamAV-VDB:` fields divided by colons, and ends with the
//! time of the build in seconds.

use std::path::Path;
use tokio::io::AsyncReadExt;

pub const FOLDER: &str = "/var/lib/clamav";
const HEADER: u64 = 512;
/// The daily database as FreshClam downloads it and as it rebuilds it from the differences.
const DAILY: [&str; 2] = ["daily.cvd", "daily.cld"];
/// The age ClamAV itself starts to warn at.
const OLD_AFTER_MS: i64 = 7 * 24 * 60 * 60 * 1000;

/// The build time of a database in milliseconds, out of its header.
fn built_at(header: &[u8]) -> Option<i64> {
    let text = String::from_utf8_lossy(header);
    let seconds: i64 = text
        .strip_prefix("ClamAV-VDB:")?
        .trim_end_matches(['\0', ' ', '\n'])
        .rsplit(':')
        .next()?
        .parse()
        .ok()?;
    seconds.checked_mul(1000).filter(|time| *time > 0)
}

async fn header(path: &Path) -> Option<Vec<u8>> {
    let mut bytes = Vec::new();
    tokio::fs::File::open(path)
        .await
        .ok()?
        .take(HEADER)
        .read_to_end(&mut bytes)
        .await
        .ok()?;
    Some(bytes)
}

/// When the signatures in `folder` were built, or `None` when there are none to read.
pub async fn updated_at(folder: &Path) -> Option<i64> {
    let mut newest = None;
    for name in DAILY {
        if let Some(bytes) = header(&folder.join(name)).await {
            newest = newest.max(built_at(&bytes));
        }
    }
    newest
}

pub fn outdated(updated_at: i64, now: i64) -> bool {
    now - updated_at > OLD_AFTER_MS
}

#[cfg(test)]
#[path = "../../../../tests/apps/services/antivirus/definitions.rs"]
mod tests;
