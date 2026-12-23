//! Reads the memory and processor time of the units of the NAS from the cgroups of systemd, and the
//! totals of the machine from `/proc`. Only a few small files a unit, never the list of processes,
//! except for the processes named in an alert.

use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
};

const KIB: u64 = 1024;
/// Clock ticks a second of the processor times in `/proc/<pid>/stat`.
const TICKS: u64 = 100;
const APPS_SLICE: &str = "system-nas\\x2dapp.slice";
const APP_UNIT: (&str, &str) = ("nas-app@", ".service");

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Machine,
    Swap,
    Launcher,
    Gateway,
    Engine,
    Trace,
    App,
    Service,
    System,
    Other,
}

impl Kind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Machine => "machine",
            Self::Swap => "swap",
            Self::Launcher => "launcher",
            Self::Gateway => "gateway",
            Self::Engine => "engine",
            Self::Trace => "trace",
            Self::App => "app",
            Self::Service => "service",
            Self::System => "system",
            Self::Other => "other",
        }
    }

    pub fn parse(value: &str) -> Self {
        match value {
            "machine" => Self::Machine,
            "swap" => Self::Swap,
            "launcher" => Self::Launcher,
            "gateway" => Self::Gateway,
            "engine" => Self::Engine,
            "trace" => Self::Trace,
            "app" => Self::App,
            "service" => Self::Service,
            "system" => Self::System,
            _ => Self::Other,
        }
    }
}

/// The units traced by name, with the identifier the page shows.
const FIXED: [(&str, &str, Kind); 11] = [
    ("nas-os.service", "launcher", Kind::Launcher),
    ("nas-os-gateway.service", "gateway", Kind::Gateway),
    ("nas-cipher.service", "nas-cipher", Kind::Engine),
    ("nas-os-trace.service", "trace", Kind::Trace),
    ("nas-os-antivirus.service", "antivirus", Kind::Service),
    ("nas-os-cleanup.service", "cleanup", Kind::Service),
    ("smbd.service", "smbd", Kind::System),
    ("nmbd.service", "nmbd", Kind::System),
    ("clamav-daemon.service", "clamav-daemon", Kind::System),
    ("clamav-freshclam.service", "clamav-freshclam", Kind::System),
    ("avahi-daemon.service", "avahi-daemon", Kind::System),
];

/// Identifiers the page gives to the machine as a whole, never to an application.
const MACHINE_IDS: [&str; 3] = ["machine", "swap", "other"];

/// Whether an application may be traced under `id` without mixing with a unit of the NAS.
fn free_id(id: &str) -> bool {
    !MACHINE_IDS.contains(&id) && !FIXED.iter().any(|(_, fixed, _)| *fixed == id)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tracked {
    pub id: String,
    pub kind: Kind,
    pub unit: String,
    pub path: PathBuf,
}

/// The units of the NAS that run now, found under the cgroup root of systemd.
pub fn tracked(root: &Path) -> Vec<Tracked> {
    let system = root.join("system.slice");
    let mut found: Vec<Tracked> = FIXED
        .iter()
        .filter(|(unit, _, _)| system.join(unit).is_dir())
        .map(|(unit, id, kind)| Tracked {
            id: (*id).to_owned(),
            kind: *kind,
            unit: (*unit).to_owned(),
            path: system.join(unit),
        })
        .collect();
    let apps = system.join(APPS_SLICE);
    for unit in names(&apps) {
        if let Some(id) = unit
            .strip_prefix(APP_UNIT.0)
            .and_then(|rest| rest.strip_suffix(APP_UNIT.1))
            .filter(|id| free_id(id))
        {
            found.push(Tracked {
                id: id.to_owned(),
                kind: Kind::App,
                path: apps.join(&unit),
                unit,
            });
        }
    }
    for (folder, unit) in syncthing(&system) {
        found.push(Tracked {
            id: unit.trim_end_matches(".service").to_owned(),
            kind: Kind::System,
            path: folder.join(&unit),
            unit,
        });
    }
    found.sort_by(|a, b| a.id.cmp(&b.id));
    found
}

/// Syncthing runs as `syncthing@<user>.service`, under a slice of its own.
fn syncthing(system: &Path) -> Vec<(PathBuf, String)> {
    let mut found = Vec::new();
    for name in names(system) {
        if name.starts_with("syncthing") && name.ends_with(".service") {
            found.push((system.to_path_buf(), name));
        } else if name.starts_with("system-syncthing") && name.ends_with(".slice") {
            let slice = system.join(&name);
            found.extend(
                names(&slice)
                    .into_iter()
                    .filter(|unit| unit.ends_with(".service"))
                    .map(|unit| (slice.clone(), unit)),
            );
        }
    }
    found
}

fn names(folder: &Path) -> Vec<String> {
    let Ok(entries) = fs::read_dir(folder) else {
        return Vec::new();
    };
    entries
        .flatten()
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
        .filter_map(|entry| entry.file_name().into_string().ok())
        .collect()
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Reading {
    /// Memory without the cache of the files, which the kernel gives back when it needs it.
    pub memory: u64,
    pub cpu_usec: u64,
    pub oom_kills: u64,
}

pub fn read(path: &Path) -> Option<Reading> {
    let current = fs::read_to_string(path.join("memory.current"))
        .ok()?
        .trim()
        .parse::<u64>()
        .ok()?;
    let file = field(&path.join("memory.stat"), "file").unwrap_or(0);
    Some(Reading {
        memory: current.saturating_sub(file),
        cpu_usec: field(&path.join("cpu.stat"), "usage_usec").unwrap_or(0),
        oom_kills: field(&path.join("memory.events"), "oom_kill").unwrap_or(0),
    })
}

/// The value of `name` in a file of `name value` lines.
fn field(path: &Path, name: &str) -> Option<u64> {
    fs::read_to_string(path).ok()?.lines().find_map(|line| {
        let (key, value) = line.split_once(' ')?;
        (key == name).then(|| value.trim().parse().ok())?
    })
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Machine {
    pub total: u64,
    pub available: u64,
    pub swap_total: u64,
    pub swap_free: u64,
    /// Time of the processors spent working and in all, in clock ticks.
    pub busy: u64,
    pub all: u64,
    pub cores: u64,
}

impl Machine {
    pub fn used(&self) -> u64 {
        self.total.saturating_sub(self.available)
    }

    pub fn swap_used(&self) -> u64 {
        self.swap_total.saturating_sub(self.swap_free)
    }
}

pub fn machine(proc_root: &Path) -> Option<Machine> {
    let memory = fs::read_to_string(proc_root.join("meminfo")).ok()?;
    let kib = |name: &str| {
        memory.lines().find_map(|line| {
            let rest = line.strip_prefix(name)?.strip_prefix(':')?;
            rest.split_whitespace().next()?.parse::<u64>().ok()
        })
    };
    let stat = fs::read_to_string(proc_root.join("stat")).ok()?;
    let times: Vec<u64> = stat
        .lines()
        .find(|line| line.starts_with("cpu "))?
        .split_whitespace()
        .skip(1)
        .take(8)
        .filter_map(|value| value.parse().ok())
        .collect();
    let all: u64 = times.iter().sum();
    let idle = times.get(3).copied().unwrap_or(0) + times.get(4).copied().unwrap_or(0);
    let cores = stat
        .lines()
        .filter(|line| {
            line.strip_prefix("cpu")
                .is_some_and(|rest| rest.starts_with(|c: char| c.is_ascii_digit()))
        })
        .count() as u64;
    Some(Machine {
        total: kib("MemTotal")? * KIB,
        available: kib("MemAvailable")? * KIB,
        swap_total: kib("SwapTotal").unwrap_or(0) * KIB,
        swap_free: kib("SwapFree").unwrap_or(0) * KIB,
        busy: all.saturating_sub(idle),
        all,
        cores: cores.max(1),
    })
}

/// A process named in an alert.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ProcessUse {
    pub pid: u32,
    pub name: String,
    pub memory: u64,
    pub cpu_time_ms: u64,
}

/// The processes that use the most memory, inside `unit` or on the whole machine.
pub fn top_processes(proc_root: &Path, unit: Option<&str>, limit: usize) -> Vec<ProcessUse> {
    let Ok(entries) = fs::read_dir(proc_root) else {
        return Vec::new();
    };
    let suffix = unit.map(|unit| format!("/{unit}"));
    let mut found: Vec<ProcessUse> = entries
        .flatten()
        .filter_map(|entry| entry.file_name().to_str()?.parse::<u32>().ok())
        .filter(|pid| {
            suffix.as_deref().is_none_or(|suffix| {
                fs::read_to_string(proc_root.join(format!("{pid}/cgroup")))
                    .is_ok_and(|text| text.lines().any(|line| line.ends_with(suffix)))
            })
        })
        .filter_map(|pid| process(proc_root, pid))
        .collect();
    found.sort_by_key(|process| std::cmp::Reverse(process.memory));
    found.truncate(limit);
    found
}

fn process(proc_root: &Path, pid: u32) -> Option<ProcessUse> {
    let status = fs::read_to_string(proc_root.join(format!("{pid}/status"))).ok()?;
    let value = |name: &str| {
        status.lines().find_map(|line| {
            let rest = line.strip_prefix(name)?.strip_prefix(':')?;
            Some(rest.trim().to_owned())
        })
    };
    let memory = value("VmRSS")
        .and_then(|text| text.split_whitespace().next()?.parse::<u64>().ok())
        .unwrap_or(0)
        * KIB;
    let stat = fs::read_to_string(proc_root.join(format!("{pid}/stat"))).ok()?;
    let after_name = stat.rsplit_once(')')?.1;
    let fields: Vec<&str> = after_name.split_whitespace().collect();
    let ticks = |index: usize| {
        fields
            .get(index)
            .and_then(|value| value.parse::<u64>().ok())
            .unwrap_or(0)
    };
    Some(ProcessUse {
        pid,
        name: value("Name").unwrap_or_default(),
        memory,
        cpu_time_ms: (ticks(11) + ticks(12)) * 1000 / TICKS,
    })
}

#[cfg(test)]
#[path = "../../../tests/services/performance/cgroups.rs"]
mod tests;
