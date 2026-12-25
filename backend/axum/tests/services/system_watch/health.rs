use super::*;
use serde_json::json;

#[test]
fn a_sound_disk_has_nothing_to_say() {
    let ata = json!({
        "smart_status": { "passed": true },
        "ata_smart_attributes": { "table": [
            { "id": 5, "name": "Reallocated_Sector_Ct", "raw": { "value": 0 } },
            { "id": 9, "name": "Power_On_Hours", "raw": { "value": 41233 } }
        ]}
    });
    assert_eq!(assess(&ata), (Health::Good, Vec::new()));
    assert_eq!(assess(&json!({})), (Health::Good, Vec::new()));
}

#[test]
fn damaged_sectors_and_a_failed_diagnosis_are_told_apart() {
    let table = json!({ "table": [
        { "id": 5, "name": "Reallocated_Sector_Ct", "raw": { "value": 12 } },
        { "id": 197, "name": "Current_Pending_Sector", "raw": { "value": 1 } }
    ]});
    let damaged = assess(&json!({
        "smart_status": { "passed": true }, "ata_smart_attributes": table
    }));
    assert_eq!(damaged.0, Health::Damaged);
    assert_eq!(
        damaged.1,
        ["Reallocated_Sector_Ct: 12", "Current_Pending_Sector: 1"]
    );
    let failing = assess(&json!({
        "smart_status": { "passed": false }, "ata_smart_attributes": table
    }));
    assert_eq!(failing.0, Health::Failing);
    assert_eq!(failing.1.len(), 3);
}

#[test]
fn an_nvme_disk_is_read_from_its_own_log() {
    let disk = |warning: u64, spare: u64, errors: u64| {
        assess(&json!({
            "smart_status": { "passed": true },
            "nvme_smart_health_information_log": {
                "critical_warning": warning,
                "available_spare": spare,
                "available_spare_threshold": 10,
                "media_errors": errors
            }
        }))
        .0
    };
    assert_eq!(disk(0, 100, 0), Health::Good);
    assert_eq!(disk(0, 100, 3), Health::Damaged);
    assert_eq!(disk(0, 9, 0), Health::Failing);
    assert_eq!(disk(4, 100, 0), Health::Failing);
}
