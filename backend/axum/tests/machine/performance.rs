use crate::support::Machine;
use nas_os_axum::services::{
    database, health_watch,
    performance::{
        self,
        cgroups::Kind,
        store::{self, Sample, UnitState, MINUTE_MS},
    },
};

#[tokio::test]
async fn turns_the_tracing_on_and_off_through_the_root_helper() {
    let machine = Machine::get();
    std::fs::create_dir_all(machine.root.join("enabled")).expect("enabled folder");

    std::fs::write(machine.root.join("enabled/nas-os-trace.service"), "").expect("enabled");
    std::fs::create_dir_all(machine.root.join("trace")).expect("runtime folder");
    let state = performance::set_service(true).await.expect("turned on");
    assert!(state.enabled && state.running);
    assert_eq!(
        machine
            .calls("systemctl start nas-os-performance@trace-on.service")
            .len(),
        1
    );

    std::fs::remove_file(machine.root.join("enabled/nas-os-trace.service")).expect("disabled");
    std::fs::remove_dir(machine.root.join("trace")).expect("runtime gone");
    let state = performance::set_service(false).await.expect("turned off");
    assert!(!state.enabled && !state.running);

    machine.fail_unit("nas-os-performance@trace-off.service", Some("denied"));
    let refused = performance::set_service(false).await.unwrap_err();
    assert_eq!(refused.0, axum::http::StatusCode::SERVICE_UNAVAILABLE);
    machine.fail_unit("nas-os-performance@trace-off.service", None);
}

#[tokio::test]
async fn the_watchdog_counts_as_applied_only_from_the_next_start() {
    let machine = Machine::get();
    let dropin = performance::watchdog_dropin();
    std::fs::create_dir_all(dropin.parent().expect("folder")).expect("drop-in folder");
    std::fs::write(&dropin, "[Service]\nWatchdogSec=120\n").expect("drop-in");
    let state = performance::set_watchdog(true).await.expect("turned on");
    assert!(state.enabled);
    assert!(!state.applied, "the running launcher is not watched yet");
    assert_eq!(
        machine
            .calls("systemctl start nas-os-performance@watchdog-on.service")
            .len(),
        1
    );

    std::fs::remove_file(&dropin).expect("drop-in removed");
    assert!(!performance::set_watchdog(false).await.expect("off").enabled);
}

#[tokio::test]
async fn names_the_applications_among_the_traced_units() {
    let dir = Machine::get().root.join("performance");
    let pool = store::open(&dir.join("trace.db")).await.expect("database");
    let at = nas_os_axum::utils::now_ms() / MINUTE_MS * MINUTE_MS;
    let sample = Sample {
        unit: "mailer".into(),
        kind: Kind::App,
        memory: 10,
        memory_max: 12,
        cpu: 1,
        cpu_max: 2,
    };
    store::write_minute(&pool, at, &[(sample, UnitState::default())])
        .await
        .expect("minute");
    let launcher = database::open_in_memory().await.expect("launcher");
    let overview = performance::overview(&pool, &launcher)
        .await
        .expect("overview");
    assert!(overview.available);
    assert_eq!(overview.units[0].name.as_deref(), Some("Email"));
}

#[tokio::test]
async fn does_not_restart_an_application_that_answers() {
    Machine::get();
    let recovery = health_watch::recover("mailer").await.expect("recovered");
    assert!(!recovery.restarted);
    let missing = health_watch::recover("ghost").await.unwrap_err();
    assert_eq!(missing.0, axum::http::StatusCode::NOT_FOUND);
}
