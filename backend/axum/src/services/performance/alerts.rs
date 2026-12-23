//! The rules that turn the readings into alerts. Plain functions over the history, so that every
//! threshold is checked without a machine.

use super::settings::{Group, Thresholds};
use serde::{Deserialize, Serialize};

const MIB: u64 = 1024 * 1024;
/// Fewer requests than these in the window say nothing about an application.
const MIN_REQUESTS: u64 = 10;
/// Earlier operations of the same kind needed before one of them counts as slow.
const MIN_OPERATIONS: usize = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub enum AlertKind {
    Requests,
    MemoryGrowth,
    OutOfMemory,
    MachineMemory,
    Swap,
    Cpu,
    MachineCpu,
    OperationSlow,
    OperationStalled,
    Unresponsive,
}

impl AlertKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Requests => "requests",
            Self::MemoryGrowth => "memoryGrowth",
            Self::OutOfMemory => "outOfMemory",
            Self::MachineMemory => "machineMemory",
            Self::Swap => "swap",
            Self::Cpu => "cpu",
            Self::MachineCpu => "machineCpu",
            Self::OperationSlow => "operationSlow",
            Self::OperationStalled => "operationStalled",
            Self::Unresponsive => "unresponsive",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        [
            Self::Requests,
            Self::MemoryGrowth,
            Self::OutOfMemory,
            Self::MachineMemory,
            Self::Swap,
            Self::Cpu,
            Self::MachineCpu,
            Self::OperationSlow,
            Self::OperationStalled,
            Self::Unresponsive,
        ]
        .into_iter()
        .find(|kind| kind.as_str() == value)
    }

    pub fn group(self) -> Group {
        match self {
            Self::MemoryGrowth | Self::OutOfMemory | Self::MachineMemory | Self::Swap => {
                Group::Memory
            }
            Self::Cpu | Self::MachineCpu => Group::Cpu,
            Self::Requests | Self::Unresponsive => Group::Requests,
            Self::OperationSlow | Self::OperationStalled => Group::Operations,
        }
    }

    /// The key of the notification the launcher translates.
    pub fn notice(self) -> &'static str {
        match self {
            Self::Requests => "performanceRequests",
            Self::MemoryGrowth => "performanceMemoryGrowth",
            Self::OutOfMemory => "performanceOutOfMemory",
            Self::MachineMemory => "performanceMachineMemory",
            Self::Swap => "performanceSwap",
            Self::Cpu => "performanceCpu",
            Self::MachineCpu => "performanceMachineCpu",
            Self::OperationSlow => "performanceOperationSlow",
            Self::OperationStalled => "performanceOperationStalled",
            Self::Unresponsive => "performanceUnresponsive",
        }
    }
}

/// A value past its threshold. `value` and `normal` share the unit of the kind, bytes for the
/// memory, percent for shares and processor, milliseconds for times and minutes for a stop.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Alert {
    pub unit: String,
    pub kind: AlertKind,
    pub value: u64,
    pub normal: u64,
}

impl Alert {
    pub fn new(unit: &str, kind: AlertKind, value: u64, normal: u64) -> Self {
        Self {
            unit: unit.to_owned(),
            kind,
            value,
            normal,
        }
    }
}

/// Requests of an application over the window of the threshold.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RequestTotals {
    pub app: String,
    pub count: u64,
    pub slow: u64,
}

pub fn requests(totals: &[RequestTotals], thresholds: &Thresholds) -> Vec<Alert> {
    let limit = u64::from(thresholds.slow_share);
    totals
        .iter()
        .filter(|total| total.count >= MIN_REQUESTS)
        .filter_map(|total| {
            let share = total.slow * 100 / total.count;
            (share >= limit).then(|| Alert::new(&total.app, AlertKind::Requests, share, limit))
        })
        .collect()
}

/// Memory that grew hour after hour without ever going down. `hourly` holds the averages of the
/// last hours, the oldest first.
pub fn growth(unit: &str, hourly: &[u64], thresholds: &Thresholds) -> Option<Alert> {
    let hours = thresholds.growth_hours as usize;
    if hours < 1 || hourly.len() < hours + 1 {
        return None;
    }
    let window = &hourly[hourly.len() - hours - 1..];
    let (first, last) = (window[0], window[hours]);
    let steady = window.windows(2).all(|pair| pair[1] >= pair[0]);
    let enough = (first * u64::from(thresholds.growth_percent) / 100)
        .max(u64::from(thresholds.growth_mb) * MIB);
    (steady && last.saturating_sub(first) >= enough)
        .then(|| Alert::new(unit, AlertKind::MemoryGrowth, last, first))
}

pub fn out_of_memory(unit: &str, before: u64, now: u64) -> Option<Alert> {
    (now > before).then(|| Alert::new(unit, AlertKind::OutOfMemory, now - before, 0))
}

/// The share of memory available in each of the last minutes, the oldest first.
pub fn short_memory(available: &[u64], thresholds: &Thresholds) -> Option<Alert> {
    let minutes = thresholds.available_minutes as usize;
    let limit = u64::from(thresholds.available_percent);
    let recent = available.get(available.len().checked_sub(minutes)?..)?;
    let highest = recent.iter().copied().max()?;
    (minutes > 0 && highest < limit)
        .then(|| Alert::new("machine", AlertKind::MachineMemory, highest, limit))
}

pub fn swap(used: u64, total: u64, thresholds: &Thresholds) -> Option<Alert> {
    let limit = u64::from(thresholds.swap_percent);
    let share = (used * 100).checked_div(total)?;
    (share > limit).then(|| Alert::new("swap", AlertKind::Swap, share, limit))
}

/// A processor share kept for the last minutes, in hundredths of a percent, the oldest first.
pub fn busy(
    unit: &str,
    kind: AlertKind,
    shares: &[u64],
    percent: u32,
    minutes: u32,
) -> Option<Alert> {
    let minutes = minutes as usize;
    let limit = u64::from(percent) * 100;
    let recent = shares.get(shares.len().checked_sub(minutes)?..)?;
    let lowest = recent.iter().copied().min()?;
    (minutes > 0 && lowest >= limit)
        .then(|| Alert::new(unit, kind, lowest / 100, u64::from(percent)))
}

pub fn median(values: &[u64]) -> Option<u64> {
    let mut sorted = values.to_vec();
    sorted.sort_unstable();
    let middle = sorted.len() / 2;
    match sorted.len() {
        0 => None,
        length if length % 2 == 0 => Some((sorted[middle - 1] + sorted[middle]) / 2),
        _ => Some(sorted[middle]),
    }
}

/// An operation that lasted more than its factor times the median of the earlier ones of its kind.
pub fn slow_operation(
    unit: &str,
    duration: u64,
    earlier: &[u64],
    thresholds: &Thresholds,
) -> Option<Alert> {
    if earlier.len() < MIN_OPERATIONS {
        return None;
    }
    let normal = median(earlier)?;
    (duration > normal * u64::from(thresholds.operation_factor))
        .then(|| Alert::new(unit, AlertKind::OperationSlow, duration, normal))
}

/// An operation still running whose last progress is older than the threshold.
pub fn stalled(unit: &str, quiet_ms: u64, thresholds: &Thresholds) -> Option<Alert> {
    let limit = u64::from(thresholds.stalled_minutes) * 60_000;
    (quiet_ms >= limit).then(|| Alert::new(unit, AlertKind::OperationStalled, quiet_ms, limit))
}

#[cfg(test)]
#[path = "../../../tests/services/performance/alerts.rs"]
mod tests;
