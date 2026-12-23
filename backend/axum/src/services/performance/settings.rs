//! What the performance tracing notifies, and the thresholds past which a value is unusual.

use crate::{http::error::ApiFailure, services::manifest};
use serde::{Deserialize, Serialize};
use std::ops::RangeInclusive;

/// The most applications that can be left out of the alerts.
const MAX_EXCLUDED: usize = 64;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Thresholds {
    /// A request slower than this counts as slow.
    pub slow_request_ms: u32,
    /// The share of slow requests of an application, in percent, that makes an alert.
    pub slow_share: u32,
    /// For how long the slow requests have to last.
    pub request_minutes: u32,
    /// For how long the memory of a unit has to grow without going down.
    pub growth_hours: u32,
    pub growth_percent: u32,
    pub growth_mb: u32,
    /// The memory still available on the machine, in percent, below which it is short.
    pub available_percent: u32,
    pub available_minutes: u32,
    pub swap_percent: u32,
    /// The share of the processor of the whole machine one unit may use for long.
    pub unit_cpu_percent: u32,
    pub unit_cpu_minutes: u32,
    pub machine_cpu_percent: u32,
    pub machine_cpu_minutes: u32,
    /// How many times the median of its kind an operation may last.
    pub operation_factor: u32,
    /// For how long an operation may go on without progress.
    pub stalled_minutes: u32,
}

impl Default for Thresholds {
    fn default() -> Self {
        Self {
            slow_request_ms: 2000,
            slow_share: 5,
            request_minutes: 5,
            growth_hours: 6,
            growth_percent: 50,
            growth_mb: 64,
            available_percent: 10,
            available_minutes: 5,
            swap_percent: 50,
            unit_cpu_percent: 80,
            unit_cpu_minutes: 10,
            machine_cpu_percent: 90,
            machine_cpu_minutes: 15,
            operation_factor: 3,
            stalled_minutes: 30,
        }
    }
}

impl Thresholds {
    fn ranges(&self) -> [(u32, RangeInclusive<u32>); 15] {
        [
            (self.slow_request_ms, 100..=60_000),
            (self.slow_share, 1..=100),
            (self.request_minutes, 1..=60),
            (self.growth_hours, 1..=24),
            (self.growth_percent, 5..=1000),
            (self.growth_mb, 1..=65_536),
            (self.available_percent, 1..=50),
            (self.available_minutes, 1..=60),
            (self.swap_percent, 1..=100),
            (self.unit_cpu_percent, 5..=100),
            (self.unit_cpu_minutes, 1..=120),
            (self.machine_cpu_percent, 5..=100),
            (self.machine_cpu_minutes, 1..=120),
            (self.operation_factor, 2..=20),
            (self.stalled_minutes, 5..=1440),
        ]
    }
}

/// The groups of alerts that can be notified one by one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Group {
    Memory,
    Cpu,
    Requests,
    Operations,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Settings {
    /// Whether an alert becomes a notification at all.
    pub notify: bool,
    pub memory: bool,
    pub cpu: bool,
    pub requests: bool,
    pub operations: bool,
    pub thresholds: Thresholds,
    /// Applications whose values never make an alert.
    pub excluded: Vec<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            notify: true,
            memory: true,
            cpu: true,
            requests: true,
            operations: true,
            thresholds: Thresholds::default(),
            excluded: Vec::new(),
        }
    }
}

impl Settings {
    pub fn validate(&self) -> Result<(), ApiFailure> {
        if let Some((value, range)) = self
            .thresholds
            .ranges()
            .into_iter()
            .find(|(value, range)| !range.contains(value))
        {
            return Err(ApiFailure::bad(format!(
                "a threshold of {value} is outside {}..={}",
                range.start(),
                range.end()
            )));
        }
        if self.excluded.len() > MAX_EXCLUDED
            || !self.excluded.iter().all(|id| manifest::is_identifier(id))
        {
            return Err(ApiFailure::bad("invalid list of excluded applications"));
        }
        Ok(())
    }

    /// Whether an alert of `group` about `unit` becomes a notification.
    pub fn notifies(&self, group: Group, unit: &str) -> bool {
        let wanted = match group {
            Group::Memory => self.memory,
            Group::Cpu => self.cpu,
            Group::Requests => self.requests,
            Group::Operations => self.operations,
        };
        self.notify && wanted && !self.excludes(unit)
    }

    pub fn excludes(&self, unit: &str) -> bool {
        self.excluded.iter().any(|id| id == unit)
    }
}

#[cfg(test)]
#[path = "../../../tests/services/performance/settings.rs"]
mod tests;
