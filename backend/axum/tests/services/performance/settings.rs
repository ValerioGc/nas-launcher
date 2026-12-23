use super::*;

#[test]
fn the_defaults_are_valid_and_notify_everything() {
    let settings = Settings::default();
    settings.validate().expect("valid defaults");
    for group in [
        Group::Memory,
        Group::Cpu,
        Group::Requests,
        Group::Operations,
    ] {
        assert!(settings.notifies(group, "nas-file-manager"));
    }
    assert_eq!(settings.thresholds.slow_request_ms, 2000);
    assert_eq!(settings.thresholds.operation_factor, 3);
}

#[test]
fn refuses_a_threshold_outside_its_range() {
    let mut settings = Settings::default();
    settings.thresholds.unit_cpu_percent = 101;
    let refused = settings.validate().unwrap_err();
    assert_eq!(refused.0, axum::http::StatusCode::BAD_REQUEST);
    assert!(refused.1.contains("101"), "{}", refused.1);

    let mut settings = Settings::default();
    settings.thresholds.slow_request_ms = 50;
    assert!(settings.validate().is_err());
}

#[test]
fn refuses_an_invalid_list_of_excluded_applications() {
    let mut settings = Settings {
        excluded: vec!["../etc".to_owned()],
        ..Settings::default()
    };
    assert!(settings.validate().is_err());
    settings.excluded = (0..65).map(|index| format!("app{index}")).collect();
    assert!(settings.validate().is_err());
}

#[test]
fn notifies_only_what_is_turned_on_and_not_excluded() {
    let mut settings = Settings {
        cpu: false,
        excluded: vec!["nas-backup-manager".to_owned()],
        ..Settings::default()
    };
    assert!(!settings.notifies(Group::Cpu, "nas-file-manager"));
    assert!(settings.notifies(Group::Memory, "nas-file-manager"));
    assert!(!settings.notifies(Group::Memory, "nas-backup-manager"));
    assert!(settings.excludes("nas-backup-manager"));

    settings.notify = false;
    assert!(!settings.notifies(Group::Memory, "nas-file-manager"));
}

#[test]
fn reads_and_writes_camel_case_and_refuses_unknown_fields() {
    let text = serde_json::to_string(&Settings::default()).expect("json");
    assert!(text.contains("\"slowRequestMs\":2000"));
    assert!(text.contains("\"excluded\":[]"));
    let back: Settings = serde_json::from_str(&text).expect("read back");
    assert_eq!(back, Settings::default());
    let unknown = text.replacen("\"notify\"", "\"other\":1,\"notify\"", 1);
    assert!(serde_json::from_str::<Settings>(&unknown).is_err());
}
