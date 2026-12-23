//! The tracing service, `nas-os-axum --trace` in `nas-os-trace.service`. Every 10 seconds it reads
//! the cgroups of the units, once a minute it writes their averages and peaks, reads the operations
//! that ended and checks the thresholds. It writes to the journal only events, never the readings.

use super::{
    alerts::{self, Alert, AlertKind},
    cgroups::{self, Kind, Machine, Reading, Tracked},
    settings::Settings,
    store::{self, Operation, Sample, UnitState, DAY_MS, HOUR_MS, MINUTE_MS},
};
use crate::{
    services::{
        database,
        notifications::{self, Notice, Tone},
        watchdog,
    },
    utils::now_ms,
};
use sqlx::SqlitePool;
use std::{
    collections::{BTreeMap, HashMap},
    path::PathBuf,
    time::{Duration, Instant},
};

const EVERY: Duration = Duration::from_secs(10);
const PROBE_TIMEOUT: Duration = Duration::from_secs(5);
const SHOW_TIMEOUT: Duration = Duration::from_secs(10);
/// How many processes an alert names.
const PROCESSES: usize = 5;
/// Earlier operations of a kind compared with the one that ended.
const EARLIER: u32 = 10;
/// The growth of memory is checked every this many minutes, since it moves over hours.
const GROWTH_EVERY: i64 = 15;
/// A new highest memory is worth a line in the journal when it is this much above the last one.
const PEAK_STEP: u64 = 10;
const SOURCE: &str = "nas-system-monitor";
const TASKS_CURSOR: &str = "tasks";
/// The start of the first hour not folded yet.
const HOURS_CURSOR: &str = "hours";

/// Units whose memory and processor make alerts. The machine, the swap and the rest have rules of
/// their own.
fn watched(kind: Kind) -> bool {
    !matches!(kind, Kind::Machine | Kind::Swap | Kind::Other)
}

#[derive(Default)]
struct Accumulator {
    kind: Option<Kind>,
    memory_sum: u128,
    memory_count: u32,
    memory_max: u64,
    cpu_sum: u64,
    cpu_count: u64,
    cpu_max: u64,
}

impl Accumulator {
    fn add(&mut self, kind: Kind, memory: u64, cpu: Option<u64>) {
        self.kind = Some(kind);
        self.memory_sum += u128::from(memory);
        self.memory_count += 1;
        self.memory_max = self.memory_max.max(memory);
        if let Some(cpu) = cpu {
            self.cpu_sum += cpu;
            self.cpu_count += 1;
            self.cpu_max = self.cpu_max.max(cpu);
        }
    }

    fn sample(&self, unit: &str) -> Option<Sample> {
        let memory = self.memory_sum.checked_div(u128::from(self.memory_count))?;
        Some(Sample {
            unit: unit.to_owned(),
            kind: self.kind?,
            memory: u64::try_from(memory).unwrap_or(u64::MAX),
            memory_max: self.memory_max,
            cpu: self.cpu_sum.checked_div(self.cpu_count).unwrap_or(0),
            cpu_max: self.cpu_max,
        })
    }
}

/// Reads the units every 10 seconds and keeps the figures of the minute.
pub struct Sampler {
    cgroups: PathBuf,
    proc_root: PathBuf,
    previous: HashMap<String, (Reading, u64)>,
    previous_machine: Option<Machine>,
    last: HashMap<String, Reading>,
    units: HashMap<String, String>,
    machine: Option<Machine>,
    minute: BTreeMap<String, Accumulator>,
}

impl Sampler {
    pub fn new(cgroups: PathBuf, proc_root: PathBuf) -> Self {
        Self {
            cgroups,
            proc_root,
            previous: HashMap::new(),
            previous_machine: None,
            last: HashMap::new(),
            units: HashMap::new(),
            machine: None,
            minute: BTreeMap::new(),
        }
    }

    /// One reading, `at_us` a monotonic time in microseconds.
    pub fn read(&mut self, at_us: u64) {
        let machine = cgroups::machine(&self.proc_root);
        let cores = machine.map_or(1, |machine| machine.cores);
        let (mut traced_memory, mut traced_cpu) = (0u64, 0u64);
        let tracked = cgroups::tracked(&self.cgroups);
        self.previous
            .retain(|id, _| tracked.iter().any(|unit| unit.id == *id));
        for Tracked {
            id,
            kind,
            unit,
            path,
        } in tracked
        {
            let Some(reading) = cgroups::read(&path) else {
                continue;
            };
            let cpu = self.previous.get(&id).and_then(|(before, then)| {
                let elapsed = at_us.checked_sub(*then).filter(|elapsed| *elapsed > 0)?;
                let used = reading.cpu_usec.checked_sub(before.cpu_usec)?;
                Some(used * 10_000 / (elapsed * cores))
            });
            traced_memory += reading.memory;
            traced_cpu += cpu.unwrap_or(0);
            self.minute
                .entry(id.clone())
                .or_default()
                .add(kind, reading.memory, cpu);
            self.previous.insert(id.clone(), (reading, at_us));
            self.last.insert(id.clone(), reading);
            self.units.insert(id, unit);
        }
        let Some(machine) = machine else {
            return;
        };
        let cpu = self.previous_machine.and_then(|before| {
            let all = machine.all.checked_sub(before.all).filter(|all| *all > 0)?;
            Some(machine.busy.saturating_sub(before.busy) * 10_000 / all)
        });
        self.minute.entry("machine".to_owned()).or_default().add(
            Kind::Machine,
            machine.used(),
            cpu,
        );
        self.minute.entry("swap".to_owned()).or_default().add(
            Kind::Swap,
            machine.swap_used(),
            None,
        );
        self.minute.entry("other".to_owned()).or_default().add(
            Kind::Other,
            machine.used().saturating_sub(traced_memory),
            cpu.map(|cpu| cpu.saturating_sub(traced_cpu)),
        );
        self.previous_machine = Some(machine);
        self.machine = Some(machine);
    }

    /// The samples of the minute, which starts again empty.
    pub fn take(&mut self) -> Vec<(Sample, UnitState)> {
        let minute = std::mem::take(&mut self.minute);
        self.last.retain(|id, _| minute.contains_key(id));
        self.units.retain(|id, _| minute.contains_key(id));
        minute
            .iter()
            .filter_map(|(unit, accumulator)| {
                let sample = accumulator.sample(unit)?;
                let reading = self.last.get(unit).copied().unwrap_or_default();
                let capacity = match sample.kind {
                    Kind::Machine => self.machine.map(|machine| machine.total),
                    Kind::Swap => self.machine.map(|machine| machine.swap_total),
                    _ => None,
                };
                let state = UnitState {
                    capacity,
                    cpu_time_ms: reading.cpu_usec / 1000,
                    oom_kills: reading.oom_kills,
                    ..UnitState::default()
                };
                Some((sample, state))
            })
            .collect()
    }

    /// The systemd unit of every traced identifier, as last read.
    pub fn unit_of(&self, id: &str) -> Option<&str> {
        self.units.get(id).map(String::as_str)
    }
}

/// When every unit was last started and how many times systemd restarted it, out of
/// `systemctl show --property=Id,NRestarts,ActiveEnterTimestamp --timestamp=unix`.
pub fn parse_show(text: &str) -> HashMap<String, (Option<i64>, u64)> {
    let mut found = HashMap::new();
    for block in text.split("\n\n") {
        let mut id = None;
        let mut started = None;
        let mut restarts = 0;
        for line in block.lines() {
            match line.split_once('=') {
                Some(("Id", value)) => id = Some(value.trim().to_owned()),
                Some(("NRestarts", value)) => restarts = value.trim().parse().unwrap_or(0),
                Some(("ActiveEnterTimestamp", value)) => {
                    started = value
                        .trim()
                        .strip_prefix('@')
                        .and_then(|seconds| seconds.parse::<i64>().ok())
                        .filter(|seconds| *seconds > 0)
                        .map(|seconds| seconds * 1000);
                }
                _ => {}
            }
        }
        if let Some(id) = id {
            found.insert(id, (started, restarts));
        }
    }
    found
}

async fn systemd(units: &[&str]) -> HashMap<String, (Option<i64>, u64)> {
    if units.is_empty() {
        return HashMap::new();
    }
    let mut args = vec![
        "show",
        "--property=Id,NRestarts,ActiveEnterTimestamp",
        "--timestamp=unix",
    ];
    args.extend_from_slice(units);
    crate::utils::systemctl_output(&args, SHOW_TIMEOUT)
        .await
        .map(|text| parse_show(&text))
        .unwrap_or_default()
}

fn env_address(name: &str, default: &str) -> String {
    std::env::var(name)
        .ok()
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| default.to_owned())
}

/// Shows a value of an alert the way the notification and the journal say it.
pub fn shown(kind: AlertKind, value: u64) -> String {
    match kind {
        AlertKind::MemoryGrowth => format!("{} MB", value / (1024 * 1024)),
        AlertKind::OperationSlow | AlertKind::OperationStalled => {
            let minutes = value / MINUTE_MS as u64;
            if minutes > 0 {
                format!("{minutes} min")
            } else {
                format!("{} s", value / 1000)
            }
        }
        AlertKind::Unresponsive => format!("{value} min"),
        AlertKind::OutOfMemory => value.to_string(),
        _ => format!("{value}%"),
    }
}

pub struct Trace {
    store: SqlitePool,
    launcher: SqlitePool,
    sampler: Sampler,
    proc_root: PathBuf,
    probes: [(&'static str, String); 2],
    /// The minutes in a row launcher and gateway did not answer.
    down: HashMap<&'static str, u64>,
    oom: HashMap<String, u64>,
    settings: Option<Settings>,
}

impl Trace {
    pub fn new(
        store: SqlitePool,
        launcher: SqlitePool,
        cgroups: PathBuf,
        proc_root: PathBuf,
    ) -> Self {
        Self {
            store,
            launcher,
            sampler: Sampler::new(cgroups, proc_root.clone()),
            proc_root,
            probes: [
                (
                    "launcher",
                    env_address("NAS_TRACE_LAUNCHER", "127.0.0.1:3000"),
                ),
                (
                    "gateway",
                    env_address("NAS_TRACE_GATEWAY", "127.0.0.1:8081"),
                ),
            ],
            down: HashMap::new(),
            oom: HashMap::new(),
            settings: None,
        }
    }

    /// Where the launcher and the gateway answer, the loopback ports by default.
    pub fn probing(&mut self, launcher: &str, gateway: &str) {
        self.probes = [
            ("launcher", launcher.to_owned()),
            ("gateway", gateway.to_owned()),
        ];
    }

    pub fn read(&mut self, at_us: u64) {
        self.sampler.read(at_us);
    }

    /// Writes the minute starting at `at` and checks the thresholds.
    pub async fn minute(&mut self, at: i64) -> Result<(), String> {
        let settings = store::settings(&self.store).await;
        if self
            .settings
            .as_ref()
            .is_some_and(|before| *before != settings)
        {
            println!("the settings of the tracing changed");
        }
        let mut entries = self.sampler.take();
        let units: Vec<String> = entries
            .iter()
            .filter_map(|(sample, _)| self.sampler.unit_of(&sample.unit).map(str::to_owned))
            .collect();
        let names: Vec<&str> = units.iter().map(String::as_str).collect();
        let shown = systemd(&names).await;
        let mut stopped = Vec::new();
        let [(first, first_at), (second, second_at)] = &self.probes;
        let (first_answer, second_answer) = tokio::join!(
            watchdog::answers(first_at, PROBE_TIMEOUT),
            watchdog::answers(second_at, PROBE_TIMEOUT)
        );
        for (name, answer) in [(*first, first_answer), (*second, second_answer)] {
            if let Some((_, state)) = entries.iter_mut().find(|(sample, _)| sample.unit == name) {
                state.response_ms = answer.map(|time| u64::try_from(time.as_millis()).unwrap_or(0));
            }
            match answer {
                Some(_) => {
                    if let Some(misses) = self.down.remove(name).filter(|misses| *misses >= 2) {
                        stopped.push((name, misses));
                    }
                }
                None => *self.down.entry(name).or_default() += 1,
            }
        }
        for (sample, state) in &mut entries {
            if let Some((started, restarts)) = self
                .sampler
                .unit_of(&sample.unit)
                .and_then(|unit| shown.get(unit))
            {
                state.started_at = *started;
                state.restarts = *restarts;
            }
        }

        let peaks = store::write_minute(&self.store, at, &entries).await?;
        for peak in peaks
            .iter()
            .filter(|peak| peak.before > 0 && peak.now > peak.before * (100 + PEAK_STEP) / 100)
        {
            println!(
                "new highest memory of {}, {} MB",
                peak.unit,
                peak.now / (1024 * 1024)
            );
        }

        let mut raised = Vec::new();
        for (name, misses) in stopped {
            raised.push(Alert::new(name, AlertKind::Unresponsive, misses, 0));
        }
        let running = self.running_tasks().await;
        raised.extend(self.check(at, &entries, &settings, &running).await?);
        raised.extend(self.operations(at, &settings, &running).await?);
        for alert in raised {
            let since = self.down_since(&alert, at);
            self.raise(at, alert, &settings, since).await?;
        }

        self.fold_hours(at).await?;
        self.settings = Some(settings);
        Ok(())
    }

    /// Folds every hour that ended and is not folded yet, also those a pause or a restart of the
    /// service skipped, as long as their minutes are still kept.
    async fn fold_hours(&self, at: i64) -> Result<(), String> {
        let ended = (at + MINUTE_MS) / HOUR_MS * HOUR_MS;
        let mut hour = store::cursor(&self.store, HOURS_CURSOR)
            .await?
            .unwrap_or(ended - HOUR_MS)
            .max(ended - DAY_MS);
        if hour >= ended {
            return Ok(());
        }
        while hour < ended {
            store::roll_hour(&self.store, hour).await?;
            hour += HOUR_MS;
        }
        store::set_cursor(&self.store, HOURS_CURSOR, ended).await?;
        store::prune(&self.store, at).await
    }

    fn down_since(&self, alert: &Alert, at: i64) -> Option<i64> {
        (alert.kind == AlertKind::Unresponsive)
            .then(|| at - i64::try_from(alert.value).unwrap_or(0) * MINUTE_MS)
    }

    async fn running_tasks(&self) -> Vec<(String, i64)> {
        sqlx::query_as("SELECT source, updated_at FROM tasks WHERE state = 'running'")
            .fetch_all(&self.launcher)
            .await
            .unwrap_or_default()
    }

    /// The thresholds on memory, processor and requests.
    async fn check(
        &mut self,
        at: i64,
        entries: &[(Sample, UnitState)],
        settings: &Settings,
        running: &[(String, i64)],
    ) -> Result<Vec<Alert>, String> {
        let thresholds = &settings.thresholds;
        let mut raised = Vec::new();
        let requests = store::requests_since(
            &self.store,
            at - i64::from(thresholds.request_minutes) * MINUTE_MS,
        )
        .await?;
        raised.extend(alerts::requests(&store::totals(&requests), thresholds));

        let growth_due = (at / MINUTE_MS) % GROWTH_EVERY == 0;
        for (sample, state) in entries {
            let unit = sample.unit.as_str();
            let before = self.oom.insert(unit.to_owned(), state.oom_kills);
            if let Some(alert) =
                before.and_then(|before| alerts::out_of_memory(unit, before, state.oom_kills))
            {
                raised.push(alert);
            }
            if !watched(sample.kind) {
                continue;
            }
            if growth_due {
                let hours = i64::from(thresholds.growth_hours) + 1;
                let hourly =
                    store::hourly_memory(&self.store, unit, at - hours * HOUR_MS, at).await?;
                raised.extend(alerts::growth(unit, &hourly, thresholds));
            }
            if !running.iter().any(|(source, _)| source == unit) {
                let recent = store::recent(&self.store, unit, thresholds.unit_cpu_minutes).await?;
                let shares: Vec<u64> = recent.iter().map(|point| point.cpu).collect();
                raised.extend(alerts::busy(
                    unit,
                    AlertKind::Cpu,
                    &shares,
                    thresholds.unit_cpu_percent,
                    thresholds.unit_cpu_minutes,
                ));
            }
        }

        if let Some((machine, state)) = entries
            .iter()
            .find(|(sample, _)| sample.kind == Kind::Machine)
        {
            let total = state.capacity.unwrap_or(0);
            let recent =
                store::recent(&self.store, &machine.unit, thresholds.available_minutes).await?;
            if total > 0 {
                let available: Vec<u64> = recent
                    .iter()
                    .map(|point| 100u64.saturating_sub(point.memory * 100 / total))
                    .collect();
                raised.extend(alerts::short_memory(&available, thresholds));
            }
            let recent =
                store::recent(&self.store, &machine.unit, thresholds.machine_cpu_minutes).await?;
            let shares: Vec<u64> = recent.iter().map(|point| point.cpu).collect();
            raised.extend(alerts::busy(
                "machine",
                AlertKind::MachineCpu,
                &shares,
                thresholds.machine_cpu_percent,
                thresholds.machine_cpu_minutes,
            ));
        }
        if let Some((swap, state)) = entries.iter().find(|(sample, _)| sample.kind == Kind::Swap) {
            raised.extend(alerts::swap(
                swap.memory,
                state.capacity.unwrap_or(0),
                thresholds,
            ));
        }
        Ok(raised)
    }

    /// The operations that ended since the last minute, and those that stopped moving.
    async fn operations(
        &mut self,
        at: i64,
        settings: &Settings,
        running: &[(String, i64)],
    ) -> Result<Vec<Alert>, String> {
        let since = match store::cursor(&self.store, TASKS_CURSOR).await? {
            Some(since) => since,
            None => {
                store::set_cursor(&self.store, TASKS_CURSOR, at).await?;
                at
            }
        };
        let ended: Vec<(String, String, String, String, i64, i64)> = sqlx::query_as(
            "SELECT id, source, name, state, created_at, updated_at FROM tasks
             WHERE updated_at > ? AND state IN ('done', 'failed', 'cancelled')
             ORDER BY updated_at",
        )
        .bind(since)
        .fetch_all(&self.launcher)
        .await
        .map_err(|error| format!("the tasks of the launcher cannot be read: {error}"))?;
        let mut raised = Vec::new();
        let mut cursor = since;
        for (task, source, name, state, created_at, updated_at) in ended {
            cursor = cursor.max(updated_at);
            let operation = Operation {
                task,
                source,
                name,
                started_at: created_at,
                duration_ms: u64::try_from(updated_at - created_at).unwrap_or(0),
                outcome: state,
            };
            let earlier = store::add_operation(&self.store, &operation, EARLIER).await?;
            if operation.outcome == "done" {
                raised.extend(alerts::slow_operation(
                    &operation.source,
                    operation.duration_ms,
                    &earlier,
                    &settings.thresholds,
                ));
            }
        }
        if cursor > since {
            store::set_cursor(&self.store, TASKS_CURSOR, cursor).await?;
        }
        for (source, updated_at) in running {
            let quiet = u64::try_from(at - updated_at).unwrap_or(0);
            raised.extend(alerts::stalled(source, quiet, &settings.thresholds));
        }
        Ok(raised)
    }

    /// Records an alert, at most once an hour for the same cause, and notifies it at most once a day.
    async fn raise(
        &self,
        at: i64,
        alert: Alert,
        settings: &Settings,
        since: Option<i64>,
    ) -> Result<(), String> {
        if settings.excludes(&alert.unit) {
            return Ok(());
        }
        let kind = alert.kind.as_str();
        if store::last_alert(&self.store, &alert.unit, kind)
            .await?
            .is_some_and(|last| last > at - HOUR_MS)
        {
            return Ok(());
        }
        let notify = settings.notifies(alert.kind.group(), &alert.unit)
            && !store::last_notified(&self.store, &alert.unit, kind)
                .await?
                .is_some_and(|last| last > at - DAY_MS);
        let unit = match alert.kind {
            AlertKind::MachineMemory | AlertKind::MachineCpu | AlertKind::Swap => None,
            _ => self.sampler.unit_of(&alert.unit),
        };
        let processes = if unit.is_some() || alert.unit == "machine" || alert.unit == "swap" {
            cgroups::top_processes(&self.proc_root, unit, PROCESSES)
        } else {
            Vec::new()
        };
        store::add_alert(&self.store, at, &alert, notify, &processes).await?;
        let (value, normal) = (
            shown(alert.kind, alert.value),
            shown(alert.kind, alert.normal),
        );
        println!("alert {kind} on {}, {value} against {normal}", alert.unit);
        if !notify {
            return Ok(());
        }
        let mut reason = format!("{kind} on {}, {value} against {normal}\n", alert.unit);
        for process in &processes {
            reason.push_str(&format!(
                "\n{} (pid {}), {} MB, {} s of processor",
                process.name,
                process.pid,
                process.memory / (1024 * 1024),
                process.cpu_time_ms / 1000
            ));
        }
        let mut notice = Notice::new(
            alert.kind.notice(),
            "Unusual resource use",
            format!(
                "{} went past a threshold ({value}, usually {normal}).",
                alert.unit
            ),
        )
        .with("unit", &alert.unit)
        .with("value", value)
        .with("normal", normal);
        if let Some(since) = since {
            notice = notice.with("sinceAt", since.to_string());
        }
        let notice = notice
            .detail(&format!("performance-{}-{kind}", alert.unit), &reason, None)
            .await;
        notifications::record(&self.launcher, SOURCE, Tone::Warning, notice).await;
        Ok(())
    }
}

/// The loop of the service, until systemd stops it.
pub async fn run() -> Result<(), String> {
    let path = store::location().ok_or("no place for the database of the tracing")?;
    let store = store::open(&path).await?;
    let launcher = database::open(&database::location().map_err(|error| error.to_string())?)
        .await
        .map_err(|error| error.to_string())?;
    let mut trace = Trace::new(
        store,
        launcher,
        crate::utils::env_path("NAS_CGROUP_ROOT", "/sys/fs/cgroup"),
        crate::utils::env_path("NAS_PROC_ROOT", "/proc"),
    );
    let mut terminate = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        .map_err(|error| format!("cannot listen for the stop: {error}"))?;
    println!("performance tracing started");
    let started = Instant::now();
    let mut every = tokio::time::interval(EVERY);
    every.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut current = now_ms() / MINUTE_MS * MINUTE_MS;
    loop {
        tokio::select! {
            _ = every.tick() => {
                let minute = now_ms() / MINUTE_MS * MINUTE_MS;
                if minute != current {
                    if let Err(reason) = trace.minute(current).await {
                        eprintln!("the minute was not traced: {reason}");
                    }
                    current = minute;
                }
                trace.read(u64::try_from(started.elapsed().as_micros()).unwrap_or(u64::MAX));
            }
            _ = terminate.recv() => break,
        }
    }
    println!("performance tracing stopped");
    Ok(())
}

#[cfg(test)]
#[path = "../../../tests/services/performance/trace.rs"]
mod tests;
