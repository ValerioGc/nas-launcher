//! How far an installation or a signature update is, read from what apt and FreshClam write.

use super::types::{OperationStep, OperationStepKind};

/// Where the packages are downloaded, then installed, then the signatures are in place, out of a
/// hundred for the whole activation.
const DOWNLOADED: f64 = 25.0;
pub const INSTALLED: f64 = 60.0;
pub const SIGNED: f64 = 95.0;

/// The databases in the order FreshClam updates them, with the part of the update each one takes.
const DATABASES: [(&str, f64, f64); 3] = [
    ("daily", 0.0, 30.0),
    ("main", 30.0, 95.0),
    ("bytecode", 95.0, 100.0),
];
/// The part of a database that is its download. The rest is its verification.
const DOWNLOAD_SHARE: f64 = 0.9;

fn between(from: f64, to: f64, percent: f64) -> f64 {
    from + (to - from) * percent.clamp(0.0, 100.0) / 100.0
}

/// Reads the last step of an `APT::Status-Fd` file, with its place in the activation.
pub fn packages(text: &str) -> Option<(f64, OperationStep)> {
    text.lines().rev().find_map(|line| {
        let mut parts = line.splitn(4, ':');
        let (source, name) = (parts.next()?, parts.next()?);
        let percent = parts
            .next()?
            .parse::<f64>()
            .ok()
            .filter(|number| (0.0..=100.0).contains(number))?;
        let description = parts.next()?;
        let (from, to, kind, name) = match source {
            "dlstatus" => (
                0.0,
                DOWNLOADED,
                OperationStepKind::Download,
                counted(description),
            ),
            // "Running dpkg" names no package, so the step before it stays.
            "pmstatus" if name != "dpkg-exec" => (
                DOWNLOADED,
                INSTALLED,
                if configures(description) {
                    OperationStepKind::Configure
                } else {
                    OperationStepKind::Unpack
                },
                Some(name.to_owned()),
            ),
            _ => return None,
        };
        Some((
            between(from, to, percent),
            OperationStep {
                kind,
                name,
                progress: Some(percent),
            },
        ))
    })
}

fn configures(description: &str) -> bool {
    description.contains("onfigur")
        || description.starts_with("Installed")
        || description.contains("trigger")
}

/// "Retrieving file 3 of 12" as `3/12`.
fn counted(description: &str) -> Option<String> {
    let mut words = description.split_whitespace();
    words.find(|word| *word == "file")?;
    let file: u32 = words.next()?.parse().ok()?;
    words.next().filter(|word| *word == "of")?;
    let total: u32 = words.next()?.parse().ok()?;
    Some(format!("{file}/{total}"))
}

/// Where a step stands in a signature update.
pub fn signatures(step: &OperationStep) -> f64 {
    let Some((_, from, to)) = DATABASES
        .iter()
        .find(|(name, ..)| step.name.as_deref() == Some(name))
    else {
        return 0.0;
    };
    let percent = step.progress.unwrap_or(0.0);
    let done = if step.kind == OperationStepKind::Verify {
        between(DOWNLOAD_SHARE * 100.0, 100.0, percent)
    } else {
        percent * DOWNLOAD_SHARE
    };
    between(*from, *to, done)
}

/// Follows the output of `freshclam --stdout --show-progress`, one line at a time.
#[derive(Default)]
pub struct Freshclam {
    database: Option<&'static str>,
}

impl Freshclam {
    pub fn read(&mut self, line: &str) -> Option<OperationStep> {
        if let Some(percent) = meter(line) {
            return self.step(OperationStepKind::Signatures, percent);
        }
        if let Some((name, _)) = line.split_once(" database available for ") {
            self.database = known(name);
            return self.step(OperationStepKind::Signatures, 0.0);
        }
        if line.contains("Testing database: ") {
            return self.step(OperationStepKind::Verify, 0.0);
        }
        let (name, _) = line
            .split_once(" database is up-to-date")
            .or_else(|| line.split_once(" updated (version"))?;
        self.database = known(name.split('.').next()?);
        let step = self.step(OperationStepKind::Verify, 100.0);
        self.database = None;
        step
    }

    fn step(&self, kind: OperationStepKind, percent: f64) -> Option<OperationStep> {
        Some(OperationStep {
            kind,
            name: Some(self.database?.to_owned()),
            progress: Some(percent),
        })
    }
}

/// The name may follow the time FreshClam can write before a message.
fn known(name: &str) -> Option<&'static str> {
    let name = name.split_whitespace().last()?;
    DATABASES
        .iter()
        .map(|(database, ..)| *database)
        .find(|database| *database == name)
}

/// The percentage in a line such as `Time: 1.0s, ETA: 2.0s [==>   ]   12.34MiB/62.50MiB`.
pub fn meter(line: &str) -> Option<f64> {
    let (_, amounts) = line
        .contains("Time: ")
        .then(|| line.rsplit_once("] "))
        .flatten()?;
    let (done, total) = amounts.split_once('/')?;
    let total = bytes(total).filter(|total| *total > 0.0)?;
    Some((bytes(done)? * 100.0 / total).clamp(0.0, 100.0))
}

fn bytes(text: &str) -> Option<f64> {
    let text = text.trim();
    let split = text.find(|letter: char| letter.is_ascii_alphabetic())?;
    let (number, unit) = text.split_at(split);
    let factor = if unit.starts_with("MiB") {
        1024.0 * 1024.0
    } else if unit.starts_with("KiB") {
        1024.0
    } else {
        1.0
    };
    Some(number.parse::<f64>().ok()? * factor)
}

#[cfg(test)]
#[path = "../../../../tests/apps/services/antivirus/progress.rs"]
mod tests;
