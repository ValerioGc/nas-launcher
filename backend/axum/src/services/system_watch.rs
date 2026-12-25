//! Notices the problems of the machine nobody asked about: units that failed, antivirus signatures
//! left behind, filesystems almost full, volumes not mounted, disks that wear out and a kernel that
//! waits for a restart. Every two minutes the launcher reads the state of the machine. A problem
//! that lasts makes one notification, and one more when it is over. The checks only read, they
//! never repair anything.
//!
//! What was notified is kept beside the database, so a restart does not repeat it.

pub mod health;
pub mod kernel;
pub mod units;

use crate::{
    apps::services::antivirus::{self, definitions},
    services::{
        database,
        notifications::{self, Notice, Tone},
        storage::{self, inventory, SmartRequest},
    },
    utils::{self, now_ms, Mode},
};
use health::Health;
use serde::{Deserialize, Serialize};
use sqlx::SqlitePool;
use std::{
    collections::{BTreeMap, HashMap},
    path::{Path, PathBuf},
    time::Duration,
};

const EVERY: Duration = Duration::from_secs(120);
/// The rounds a problem has to be missing before it counts as over.
const CLEAR: u32 = 3;
const ALMOST_FULL: u8 = 90;
const FULL: u8 = 95;
/// How far below the threshold a notified filesystem has to go, so that it does not come and go.
const MARGIN: u8 = 2;
const HEALTH_EVERY_MS: i64 = 24 * 60 * 60 * 1000;
/// When a disk in standby is tried again. The reading leaves it asleep.
const ASLEEP_AGAIN_MS: i64 = 60 * 60 * 1000;
const STATE: &str = "system-watch.json";
const FRESHCLAM: &str = "clamav-freshclam.service";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Problem {
    ServiceFailed {
        unit: String,
    },
    ServiceRestarting {
        unit: String,
    },
    Definitions {
        updated_at: i64,
    },
    Space {
        id: String,
        name: String,
        percent: u8,
    },
    Unmounted {
        uuid: String,
        name: String,
        reason: String,
    },
    DiskHealth {
        identity: String,
        name: String,
        health: Health,
        reasons: Vec<String>,
    },
    Restart {
        kernel: String,
    },
}

/// The checks, to tell a problem that is over from one that could not be read this time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Check {
    Failed,
    Restarting,
    Definitions,
    Space,
    Volumes,
    Health,
    Kernel,
}

impl Problem {
    pub fn check(&self) -> Check {
        match self {
            Self::ServiceFailed { .. } => Check::Failed,
            Self::ServiceRestarting { .. } => Check::Restarting,
            Self::Definitions { .. } => Check::Definitions,
            Self::Space { .. } => Check::Space,
            Self::Unmounted { .. } => Check::Volumes,
            Self::DiskHealth { .. } => Check::Health,
            Self::Restart { .. } => Check::Kernel,
        }
    }

    pub fn id(&self) -> String {
        match self {
            Self::ServiceFailed { unit } => format!("failed:{unit}"),
            Self::ServiceRestarting { unit } => format!("restarting:{unit}"),
            Self::Definitions { .. } => "definitions".to_owned(),
            Self::Space { id, .. } => format!("space:{id}"),
            Self::Unmounted { uuid, .. } => format!("unmounted:{uuid}"),
            Self::DiskHealth { identity, .. } => format!("health:{identity}"),
            // One more notice for a kernel installed while another was waiting.
            Self::Restart { kernel } => format!("restart:{kernel}"),
        }
    }

    /// A worse level of a problem already notified is notified again.
    fn level(&self) -> u8 {
        match self {
            Self::Space { percent, .. } if *percent >= FULL => 2,
            Self::DiskHealth {
                health: Health::Failing,
                ..
            } => 2,
            _ => 1,
        }
    }

    /// The rounds the problem has to last before it is notified.
    fn lasts(&self) -> u32 {
        match self {
            // Tried again a few times after a failure, as at boot before the network is ready.
            Self::ServiceFailed { unit } if unit.starts_with("nas-os-apt@") => 15,
            // A NAS turned on after a while downloads the signatures on its own.
            Self::Definitions { .. } => 30,
            Self::DiskHealth { .. } | Self::Restart { .. } => 1,
            _ => 3,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    Found(Problem),
    Over(Problem),
}

/// What one round saw, and the checks that gave no answer.
#[derive(Debug, Default)]
pub struct Round {
    pub problems: Vec<Problem>,
    pub unread: Vec<Check>,
}

impl Round {
    fn take(&mut self, check: Check, found: Result<Vec<Problem>, String>) {
        match found {
            Ok(problems) => self.problems.extend(problems),
            Err(reason) => {
                eprintln!("system check {check:?} without an answer: {reason}");
                self.unread.push(check);
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Known {
    problem: Problem,
    #[serde(skip)]
    seen: u32,
    #[serde(skip)]
    missing: u32,
    /// The level notified, zero before the first notice.
    notified: u8,
}

/// The last reading of a disk.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Reading {
    next: i64,
    #[serde(default)]
    problem: Option<Problem>,
}

#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Watch {
    #[serde(default)]
    known: BTreeMap<String, Known>,
    #[serde(default)]
    disks: BTreeMap<String, Reading>,
    #[serde(skip)]
    restarts: HashMap<String, u32>,
}

impl Watch {
    /// Takes one round and says what to notify, if anything.
    pub fn observe(&mut self, round: Round) -> Vec<Event> {
        let mut events = Vec::new();
        let mut current = Vec::new();
        for problem in round.problems {
            let id = problem.id();
            let known = self.known.entry(id.clone()).or_insert_with(|| Known {
                problem: problem.clone(),
                seen: 0,
                missing: 0,
                notified: 0,
            });
            known.seen = known.seen.saturating_add(1);
            known.missing = 0;
            known.problem = problem;
            if known.seen >= known.problem.lasts() && known.problem.level() > known.notified {
                known.notified = known.problem.level();
                events.push(Event::Found(known.problem.clone()));
            }
            current.push(id);
        }
        self.known.retain(|id, known| {
            if current.contains(id) || round.unread.contains(&known.problem.check()) {
                return true;
            }
            known.seen = 0;
            known.missing += 1;
            if known.notified > 0 && known.missing < CLEAR {
                return true;
            }
            if known.notified > 0 {
                events.push(Event::Over(known.problem.clone()));
            }
            false
        });
        events
    }

    fn notified(&self, id: &str) -> bool {
        self.known.get(id).is_some_and(|known| known.notified > 0)
    }

    /// The part a restart of the launcher keeps.
    fn kept(&self) -> Self {
        let mut kept = self.clone();
        kept.known.retain(|_, known| {
            known.seen = 0;
            known.missing = 0;
            known.notified > 0
        });
        kept.restarts.clear();
        kept
    }

    /// The filesystems over the threshold, a little lower for one already notified.
    fn full(&self, usage: Vec<storage::Usage>) -> Vec<Problem> {
        usage
            .into_iter()
            .map(|volume| Problem::Space {
                id: volume.id,
                name: volume.name,
                percent: volume.percent,
            })
            .filter(|problem| {
                let limit = if self.notified(&problem.id()) {
                    ALMOST_FULL - MARGIN
                } else {
                    ALMOST_FULL
                };
                matches!(problem, Problem::Space { percent, .. } if *percent >= limit)
            })
            .collect()
    }

    async fn restarting(&mut self) -> Result<Vec<Problem>, String> {
        let now = units::restarts().await?;
        let found = units::looping(&self.restarts, &now)
            .into_iter()
            .map(|unit| Problem::ServiceRestarting { unit })
            .collect();
        self.restarts = now;
        Ok(found)
    }

    /// Reads the disks that are due, and gives the problems of the last reading of every disk.
    async fn health(&mut self, now: i64) -> Result<Vec<Problem>, String> {
        let disks = tokio::task::spawn_blocking(inventory::fixed_disks)
            .await
            .map_err(|error| error.to_string())??;
        self.disks
            .retain(|identity, _| disks.iter().any(|disk| disk.identity == *identity));
        for disk in disks {
            let due = self.disks.get(&disk.identity).is_none_or(|reading| {
                // A date too far ahead comes from a clock that was wrong.
                reading.next <= now || reading.next > now + HEALTH_EVERY_MS
            });
            if !due {
                continue;
            }
            let earlier = self
                .disks
                .get(&disk.identity)
                .and_then(|reading| reading.problem.clone());
            let answer = storage::smart_data(SmartRequest {
                device: disk.device.clone(),
            })
            .await;
            let reading = match answer {
                Ok(data) if data.get("standby").is_some() => Reading {
                    next: now + ASLEEP_AGAIN_MS,
                    problem: earlier,
                },
                Ok(data) => {
                    let (health, reasons) = health::assess(&data);
                    Reading {
                        next: now + HEALTH_EVERY_MS,
                        problem: (health != Health::Good).then(|| Problem::DiskHealth {
                            identity: disk.identity.clone(),
                            name: disk.name.clone(),
                            health,
                            reasons,
                        }),
                    }
                }
                // Many virtual and USB disks have no health to read.
                Err(_) => Reading {
                    next: now + HEALTH_EVERY_MS,
                    problem: earlier,
                },
            };
            self.disks.insert(disk.identity, reading);
        }
        Ok(self
            .disks
            .values()
            .filter_map(|reading| reading.problem.clone())
            .collect())
    }

    /// Reads the state of the machine, each check only where it is allowed to.
    pub async fn look(&mut self, db: &SqlitePool) -> Round {
        let mut round = Round::default();
        if utils::is_real(Mode::Apps) {
            let failed = units::failed().await.map(|failed| {
                failed
                    .into_iter()
                    .map(|unit| Problem::ServiceFailed { unit })
                    .collect()
            });
            round.take(Check::Failed, failed);
            round.take(Check::Restarting, self.restarting().await);
            round.take(Check::Definitions, old_definitions(db).await);
        }
        if utils::is_real(Mode::Storage) {
            let usage = storage::usage().await.map(|usage| self.full(usage));
            round.take(Check::Space, usage);
            let unmounted = storage::unmounted().await.map(|volumes| {
                volumes
                    .into_iter()
                    .map(|volume| Problem::Unmounted {
                        uuid: volume.uuid,
                        name: volume.name,
                        reason: volume.reason,
                    })
                    .collect()
            });
            round.take(Check::Volumes, unmounted);
            round.take(Check::Health, self.health(now_ms()).await);
        }
        if utils::is_real(Mode::Apt) {
            let waiting = kernel::waiting().await.map(|kernel| {
                kernel
                    .into_iter()
                    .map(|kernel| Problem::Restart { kernel })
                    .collect()
            });
            round.take(Check::Kernel, waiting);
        }
        round
    }
}

async fn old_definitions(db: &SqlitePool) -> Result<Vec<Problem>, String> {
    if !antivirus::load(db)
        .await
        .map_err(|failure| failure.1)?
        .enabled
    {
        return Ok(Vec::new());
    }
    Ok(definitions::updated_at(Path::new(definitions::FOLDER))
        .await
        .filter(|updated_at| definitions::outdated(*updated_at, now_ms()))
        .map(|updated_at| Problem::Definitions { updated_at })
        .into_iter()
        .collect())
}

/// The application or the area of the NAS a unit belongs to.
fn source_of(unit: &str) -> &'static str {
    if units::application(unit).is_some() {
        "nas-app-manager"
    } else {
        "system"
    }
}

/// The word the interface translates for the disk of the system, or the name of the volume.
fn volume_name(name: &str) -> &str {
    if name == "/" {
        "systemDisk"
    } else {
        name
    }
}

/// The notice of a problem, before the log is added, with its source and its tone.
pub fn found_notice(problem: &Problem) -> (&'static str, Tone, Notice) {
    match problem {
        Problem::ServiceFailed { unit } => {
            let name = units::shown(unit);
            (
                source_of(unit),
                Tone::Error,
                Notice::new(
                    "serviceFailed",
                    "Service stopped by an error",
                    format!("{name} ended with an error and has not recovered."),
                )
                .with("unit", name),
            )
        }
        Problem::ServiceRestarting { unit } => {
            let name = units::shown(unit);
            (
                source_of(unit),
                Tone::Error,
                Notice::new(
                    "serviceRestarting",
                    "Service restarting repeatedly",
                    format!("{name} keeps ending with an error right after the start."),
                )
                .with("unit", name),
            )
        }
        Problem::Definitions { updated_at } => (
            "nas-security-center",
            Tone::Warning,
            Notice::new(
                "antivirusOutdated",
                "Antivirus signatures out of date",
                "The antivirus signatures have not been updated for more than 7 days.",
            )
            .with("updatedAt", updated_at.to_string()),
        ),
        Problem::Space { name, percent, .. } => {
            let (key, tone, title) = if *percent >= FULL {
                ("diskSpaceCritical", Tone::Error, "Disk space running out")
            } else {
                ("diskSpaceLow", Tone::Warning, "Low disk space")
            };
            (
                "nas-disk-manager",
                tone,
                Notice::new(key, title, format!("{name} is {percent}% full."))
                    .with("disk", volume_name(name))
                    .with("percent", percent.to_string()),
            )
        }
        Problem::Unmounted { name, .. } => (
            "nas-disk-manager",
            Tone::Error,
            Notice::new(
                "diskNotMounted",
                "Volume not available",
                format!("{name} is connected but could not be mounted."),
            )
            .with("disk", name),
        ),
        Problem::DiskHealth { name, health, .. } => {
            let (key, tone, title, message) = if *health == Health::Failing {
                (
                    "diskFailing",
                    Tone::Error,
                    "Disk close to failure",
                    format!("The self-diagnosis of {name} reports a failure. A copy of its data and its replacement are recommended."),
                )
            } else {
                (
                    "diskDamaged",
                    Tone::Warning,
                    "Disk errors detected",
                    format!("{name} has damaged sectors or data that could not be read. A copy of its data is recommended."),
                )
            };
            (
                "nas-disk-manager",
                tone,
                Notice::new(key, title, message).with("disk", name),
            )
        }
        Problem::Restart { kernel } => (
            "system",
            Tone::Info,
            Notice::new(
                "restartRequired",
                "Restart required",
                format!("The system update {kernel} takes effect at the next restart."),
            )
            .with("version", kernel),
        ),
    }
}

/// The notice of a problem that is over, for those worth one.
pub fn over_notice(problem: &Problem) -> Option<(&'static str, Notice)> {
    let (source, _, notice) = found_notice(problem);
    let (key, title, message) = match problem {
        Problem::ServiceFailed { unit } | Problem::ServiceRestarting { unit } => (
            "serviceRestored",
            "Service restored",
            format!("{} works again.", units::shown(unit)),
        ),
        Problem::Definitions { .. } => (
            "antivirusUpdated",
            "Antivirus signatures updated",
            "The antivirus signatures are up to date again.".to_owned(),
        ),
        Problem::Space { name, .. } => (
            "diskSpaceFreed",
            "Disk space available again",
            format!("{name} is no longer almost full."),
        ),
        Problem::Unmounted { name, .. } => (
            "diskMounted",
            "Volume available again",
            format!("{name} is mounted."),
        ),
        Problem::DiskHealth { .. } | Problem::Restart { .. } => return None,
    };
    let mut over = Notice::new(key, title, message);
    over.params = notice
        .params
        .into_iter()
        .filter(|(name, _)| name == "unit" || name == "disk")
        .collect();
    Some((source, over))
}

/// Whether a problem no longer seen is really over, rather than gone with its application, its
/// disk or the antivirus.
async fn repaired(db: &SqlitePool, problem: &Problem) -> bool {
    match problem {
        Problem::ServiceFailed { unit } | Problem::ServiceRestarting { unit } => {
            units::is_active(unit).await
        }
        Problem::Definitions { .. } => antivirus::load(db)
            .await
            .is_ok_and(|settings| settings.enabled),
        Problem::Space { id, .. } => storage::usage()
            .await
            .is_ok_and(|usage| usage.iter().any(|volume| volume.id == *id)),
        Problem::Unmounted { uuid, .. } => storage::is_mounted(uuid).await,
        Problem::DiskHealth { .. } | Problem::Restart { .. } => false,
    }
}

/// Adds the log that explains the problem, which the Log application shows.
async fn with_log(problem: &Problem, notice: Notice) -> Notice {
    match problem {
        Problem::ServiceFailed { unit } | Problem::ServiceRestarting { unit } => {
            notice
                .detail(&format!("service-{unit}"), unit, Some(unit))
                .await
        }
        Problem::Definitions { .. } => {
            notice
                .detail("antivirus-signatures", FRESHCLAM, Some(FRESHCLAM))
                .await
        }
        Problem::Unmounted { uuid, reason, .. } => {
            notice.detail(&format!("volume-{uuid}"), reason, None).await
        }
        Problem::DiskHealth { name, reasons, .. } => {
            notice
                .detail(&format!("disk-{name}"), &reasons.join("\n"), None)
                .await
        }
        Problem::Space { .. } | Problem::Restart { .. } => notice,
    }
}

async fn report(db: &SqlitePool, event: Event) {
    match event {
        Event::Found(problem) => {
            let (source, tone, notice) = found_notice(&problem);
            let notice = with_log(&problem, notice).await;
            notifications::record(db, source, tone, notice).await;
        }
        Event::Over(problem) => {
            if let Some((source, notice)) = over_notice(&problem) {
                if repaired(db, &problem).await {
                    notifications::record(db, source, Tone::Info, notice).await;
                }
            }
        }
    }
}

async fn restored(path: &Path) -> Watch {
    tokio::fs::read(path)
        .await
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

async fn keep(path: &Path, watch: &Watch) -> Result<(), String> {
    let bytes = serde_json::to_vec(watch).map_err(|error| error.to_string())?;
    let next: PathBuf = path.with_extension("json.new");
    tokio::fs::write(&next, bytes)
        .await
        .map_err(|error| error.to_string())?;
    tokio::fs::rename(&next, path)
        .await
        .map_err(|error| error.to_string())
}

/// One round of the checks and its notices.
pub async fn check(db: &SqlitePool, watch: &mut Watch) {
    let round = watch.look(db).await;
    for event in watch.observe(round) {
        report(db, event).await;
    }
}

/// Checks the machine every two minutes for as long as the launcher runs.
pub async fn run(db: SqlitePool) {
    if ![Mode::Apps, Mode::Storage, Mode::Apt]
        .into_iter()
        .any(utils::is_real)
    {
        return;
    }
    let Some(path) = database::beside(STATE) else {
        return;
    };
    let mut watch = restored(&path).await;
    let mut kept = watch.kept();
    loop {
        // The wait comes first, to leave the start of the machine alone.
        tokio::time::sleep(EVERY).await;
        check(&db, &mut watch).await;
        let now = watch.kept();
        if now != kept {
            match keep(&path, &now).await {
                Ok(()) => kept = now,
                Err(reason) => eprintln!("the notified problems were not kept: {reason}"),
            }
        }
    }
}

#[cfg(test)]
#[path = "../../tests/services/system_watch.rs"]
mod tests;
