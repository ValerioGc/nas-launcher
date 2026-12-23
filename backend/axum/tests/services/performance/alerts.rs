use super::*;

const MB: u64 = 1024 * 1024;

fn thresholds() -> Thresholds {
    Thresholds::default()
}

#[test]
fn every_kind_has_a_name_a_group_and_a_notice() {
    for name in [
        "requests",
        "memoryGrowth",
        "outOfMemory",
        "machineMemory",
        "swap",
        "cpu",
        "machineCpu",
        "operationSlow",
        "operationStalled",
        "unresponsive",
    ] {
        let kind = AlertKind::parse(name).expect(name);
        assert_eq!(kind.as_str(), name);
        assert!(kind.notice().starts_with("performance"));
    }
    assert_eq!(AlertKind::parse("other"), None);
    assert_eq!(AlertKind::Swap.group(), Group::Memory);
    assert_eq!(AlertKind::MachineCpu.group(), Group::Cpu);
    assert_eq!(AlertKind::Unresponsive.group(), Group::Requests);
    assert_eq!(AlertKind::OperationStalled.group(), Group::Operations);
}

#[test]
fn slow_requests_count_only_with_enough_of_them() {
    let totals = [
        RequestTotals {
            app: "slow".into(),
            count: 100,
            slow: 6,
        },
        RequestTotals {
            app: "fine".into(),
            count: 100,
            slow: 4,
        },
        RequestTotals {
            app: "rare".into(),
            count: 5,
            slow: 5,
        },
    ];
    assert_eq!(
        requests(&totals, &thresholds()),
        [Alert::new("slow", AlertKind::Requests, 6, 5)]
    );
}

#[test]
fn memory_that_grows_every_hour_by_enough_is_an_alert() {
    let steady = [
        100 * MB,
        120 * MB,
        140 * MB,
        160 * MB,
        180 * MB,
        200 * MB,
        220 * MB,
    ];
    assert_eq!(
        growth("app", &steady, &thresholds()),
        Some(Alert::new(
            "app",
            AlertKind::MemoryGrowth,
            220 * MB,
            100 * MB
        ))
    );
    let dropped = [
        100 * MB,
        120 * MB,
        110 * MB,
        160 * MB,
        180 * MB,
        200 * MB,
        220 * MB,
    ];
    assert_eq!(growth("app", &dropped, &thresholds()), None);
    let small = [
        10 * MB,
        11 * MB,
        12 * MB,
        13 * MB,
        14 * MB,
        15 * MB,
        16 * MB,
    ];
    assert_eq!(
        growth("app", &small, &thresholds()),
        None,
        "less than 64 MB"
    );
    assert_eq!(
        growth("app", &steady[..5], &thresholds()),
        None,
        "too few hours"
    );
}

#[test]
fn a_new_kill_for_memory_is_an_alert() {
    assert_eq!(
        out_of_memory("app", 1, 3),
        Some(Alert::new("app", AlertKind::OutOfMemory, 2, 0))
    );
    assert_eq!(out_of_memory("app", 3, 3), None);
}

#[test]
fn memory_short_for_every_minute_of_the_window() {
    assert_eq!(
        short_memory(&[50, 8, 7, 9, 6, 5], &thresholds()),
        Some(Alert::new("machine", AlertKind::MachineMemory, 9, 10))
    );
    assert_eq!(short_memory(&[8, 7, 12, 6, 5], &thresholds()), None);
    assert_eq!(
        short_memory(&[8, 7], &thresholds()),
        None,
        "too few minutes"
    );
}

#[test]
fn swap_used_past_its_share() {
    assert_eq!(
        swap(60, 100, &thresholds()),
        Some(Alert::new("swap", AlertKind::Swap, 60, 50))
    );
    assert_eq!(swap(40, 100, &thresholds()), None);
    assert_eq!(swap(0, 0, &thresholds()), None, "no swap");
}

#[test]
fn a_processor_kept_busy_for_the_whole_window() {
    let shares = [9000, 8500, 8100, 8800];
    assert_eq!(
        busy("app", AlertKind::Cpu, &shares, 80, 3),
        Some(Alert::new("app", AlertKind::Cpu, 81, 80))
    );
    assert_eq!(
        busy("app", AlertKind::Cpu, &[9000, 7000, 9000], 80, 3),
        None
    );
    assert_eq!(busy("app", AlertKind::Cpu, &[9000], 80, 3), None);
}

#[test]
fn an_operation_much_longer_than_its_median() {
    assert_eq!(median(&[]), None);
    assert_eq!(median(&[3, 1, 2]), Some(2));
    assert_eq!(median(&[4, 1, 3, 2]), Some(2));
    assert_eq!(
        slow_operation("backup", 10_000, &[1000, 1200, 900], &thresholds()),
        Some(Alert::new("backup", AlertKind::OperationSlow, 10_000, 1000))
    );
    assert_eq!(
        slow_operation("backup", 2500, &[1000, 1200, 900], &thresholds()),
        None
    );
    assert_eq!(
        slow_operation("backup", 99_000, &[1000, 1200], &thresholds()),
        None
    );
}

#[test]
fn an_operation_without_progress_for_too_long() {
    assert_eq!(
        stalled("backup", 31 * 60_000, &thresholds()),
        Some(Alert::new(
            "backup",
            AlertKind::OperationStalled,
            31 * 60_000,
            30 * 60_000
        ))
    );
    assert_eq!(stalled("backup", 60_000, &thresholds()), None);
}
