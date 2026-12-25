//! What the S.M.A.R.T. data of a disk say about its health.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The counters of an ATA disk that stay at zero while it is sound: reallocated sectors, sectors
/// waiting to be reallocated and sectors that could not be read.
const COUNTERS: [u64; 3] = [5, 197, 198];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Health {
    Good,
    /// Damaged sectors or data that could not be read.
    Damaged,
    /// The disk itself says it is failing.
    Failing,
}

/// The health of a disk, with the values that decided it.
pub fn assess(data: &Value) -> (Health, Vec<String>) {
    let mut failing = Vec::new();
    let mut damaged = Vec::new();
    if data.pointer("/smart_status/passed") == Some(&Value::Bool(false)) {
        failing.push("S.M.A.R.T. overall health: failed".to_owned());
    }
    for attribute in data
        .pointer("/ata_smart_attributes/table")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let id = attribute.get("id").and_then(Value::as_u64);
        let raw = attribute
            .pointer("/raw/value")
            .and_then(Value::as_u64)
            .unwrap_or_default();
        if raw > 0 && id.is_some_and(|id| COUNTERS.contains(&id)) {
            let name = attribute.get("name").and_then(Value::as_str).unwrap_or("?");
            damaged.push(format!("{name}: {raw}"));
        }
    }
    if let Some(log) = data.get("nvme_smart_health_information_log") {
        let field = |name: &str| log.get(name).and_then(Value::as_u64);
        let warning = field("critical_warning").unwrap_or_default();
        if warning > 0 {
            failing.push(format!("critical_warning: {warning}"));
        }
        if let (Some(spare), Some(least)) =
            (field("available_spare"), field("available_spare_threshold"))
        {
            if spare < least {
                failing.push(format!("available_spare: {spare}%, threshold {least}%"));
            }
        }
        let errors = field("media_errors").unwrap_or_default();
        if errors > 0 {
            damaged.push(format!("media_errors: {errors}"));
        }
    }
    let health = if !failing.is_empty() {
        Health::Failing
    } else if !damaged.is_empty() {
        Health::Damaged
    } else {
        Health::Good
    };
    failing.append(&mut damaged);
    (health, failing)
}

#[cfg(test)]
#[path = "../../../tests/services/system_watch/health.rs"]
mod tests;
