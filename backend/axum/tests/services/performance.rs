use super::*;
use crate::services::performance::store::{Requests, Sample, UnitState, MINUTE_MS};

async fn pool(name: &str) -> SqlitePool {
    let dir = std::env::temp_dir().join(format!("nas-performance-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    store::open(&dir.join("trace.db")).await.expect("database")
}

async fn launcher() -> SqlitePool {
    crate::services::database::open_in_memory()
        .await
        .expect("launcher")
}

#[tokio::test]
async fn shows_the_units_with_their_peaks_requests_and_settings() {
    let pool = pool("overview").await;
    let at = now_ms() / MINUTE_MS * MINUTE_MS - MINUTE_MS;
    let entries = [
        (
            Sample {
                unit: "nas-file-manager".into(),
                kind: Kind::App,
                memory: 100,
                memory_max: 120,
                cpu: 250,
                cpu_max: 300,
            },
            UnitState::default(),
        ),
        (
            Sample {
                unit: "machine".into(),
                kind: Kind::Machine,
                memory: 1000,
                memory_max: 1100,
                cpu: 900,
                cpu_max: 1000,
            },
            UnitState {
                capacity: Some(4000),
                ..UnitState::default()
            },
        ),
    ];
    store::write_minute(&pool, at, &entries)
        .await
        .expect("minute");
    store::add_requests(
        &pool,
        at,
        &[(
            "nas-file-manager".into(),
            Requests {
                count: 4,
                slow: 1,
                failed: 0,
                total_ms: 100,
                max_ms: 70,
            },
        )],
    )
    .await
    .expect("requests");

    let overview = overview(&pool, &launcher().await).await.expect("overview");
    assert!(!overview.available, "simulated in the tests");
    assert!(!overview.service.enabled && !overview.service.running);
    assert_eq!(overview.settings, Settings::default());
    let files = overview
        .units
        .iter()
        .find(|unit| unit.id == "nas-file-manager")
        .expect("unit");
    assert_eq!(files.kind, Kind::App);
    assert_eq!(files.peak_day.map(|peak| peak.value), Some(120));
    assert_eq!(files.peak_all.value, 120);
    assert_eq!(
        files.requests,
        Some(RequestSummary {
            count: 4,
            slow: 1,
            failed: 0,
            average_ms: 25,
            max_ms: 70,
        })
    );
    let machine = overview
        .units
        .iter()
        .find(|unit| unit.id == "machine")
        .expect("machine");
    assert_eq!(
        (machine.capacity, machine.name.as_deref()),
        (Some(4000), None)
    );
    assert!(overview.operations.is_empty() && overview.alerts.is_empty());

    let points = series(&pool, "machine", Range::Day).await.expect("series");
    assert_eq!(points.len(), 1);
    assert!(series(&pool, "machine", Range::Month)
        .await
        .expect("hours")
        .is_empty());
    for unit in ["", "../x", &"a".repeat(65)] {
        assert!(series(&pool, unit, Range::Day).await.is_err(), "{unit}");
    }

    clear(&pool).await.expect("cleared");
    assert!(overview_units(&pool).await.is_empty());
}

async fn overview_units(pool: &SqlitePool) -> Vec<UnitView> {
    overview(pool, &launcher().await)
        .await
        .expect("overview")
        .units
}

#[tokio::test]
async fn saves_only_valid_settings() {
    let pool = pool("settings").await;
    let mut wanted = Settings::default();
    wanted.thresholds.slow_request_ms = 500;
    assert_eq!(
        save_settings(&pool, wanted.clone()).await.expect("saved"),
        wanted
    );
    assert_eq!(store::settings(&pool).await, wanted);
    wanted.thresholds.slow_request_ms = 1;
    assert!(save_settings(&pool, wanted).await.is_err());
}

#[tokio::test]
async fn the_switches_are_refused_outside_a_real_installation() {
    if !utils::is_real(Mode::Performance) {
        assert_eq!(
            set_service(true).await.unwrap_err().0,
            axum::http::StatusCode::SERVICE_UNAVAILABLE
        );
        assert!(set_watchdog(false).await.is_err());
    }
    assert!(watchdog_dropin().ends_with("nas-os.service.d/nas-os-watchdog.conf"));
}

fn failed(name: &str, started_at: i64) -> Operation {
    Operation {
        task: name.into(),
        source: "nas-app-manager".into(),
        name: name.into(),
        started_at,
        duration_ms: 1000,
        outcome: "failed".into(),
        detail: "no space left".into(),
        notification: None,
    }
}

fn alert(kind: &str, at: i64) -> AlertRow {
    AlertRow {
        id: at,
        at,
        unit: "nas-file-manager".into(),
        kind: kind.into(),
        value: 1,
        normal: 0,
        notified: false,
        processes: Vec::new(),
        notification: None,
    }
}

#[tokio::test]
async fn ties_failures_and_alerts_to_the_notification_with_their_log() {
    let launcher = launcher().await;
    for (id, source, key, params, at, log, tone) in [
        (
            1,
            "nas-app-manager",
            "taskFailed",
            r#"{"name":"Email"}"#,
            2000,
            Some("/l"),
            "error",
        ),
        (
            2,
            "nas-app-manager",
            "taskFailed",
            r#"{"name":"Musica"}"#,
            2010,
            Some("/l"),
            "error",
        ),
        (
            3,
            "nas-app-manager",
            "taskFailed",
            r#"{"name":"Foto"}"#,
            2020,
            None,
            "error",
        ),
        (
            4,
            "nas-system-monitor",
            "performanceCpu",
            r#"{"unit":"nas-file-manager"}"#,
            5000,
            Some("/l"),
            "warning",
        ),
        (
            5,
            "nas-system-monitor",
            "performanceCpu",
            r#"{"unit":"smbd"}"#,
            6000,
            Some("/l"),
            "warning",
        ),
        (
            6,
            "nas-antivirus",
            "antivirusFailed",
            "{}",
            2030,
            Some("/l"),
            "error",
        ),
    ] {
        sqlx::query(
            "INSERT INTO notifications (id, source, title, message, tone, read, created_at, key, params, log)
             VALUES (?, ?, 't', 'm', ?, 0, ?, ?, ?, ?)",
        )
        .bind(id)
        .bind(source)
        .bind(tone)
        .bind(at)
        .bind(key)
        .bind(params)
        .bind(log)
        .execute(&launcher)
        .await
        .expect("notification");
    }
    let mut operations = vec![
        failed("Musica", 1000),
        failed("Foto", 1000),
        failed("Musica", 9_000_000),
        Operation {
            outcome: "done".into(),
            ..failed("Musica", 1000)
        },
        Operation {
            source: "nas-antivirus".into(),
            ..failed("Scan", 1000)
        },
    ];
    let mut alerts = vec![
        alert("cpu", 4900),
        alert("cpu", 90_000_000),
        alert("memoryGrowth", 4900),
        AlertRow {
            unit: "machine".into(),
            ..alert("cpu", 4900)
        },
    ];
    link(
        &mut operations,
        &mut alerts,
        &logged(&launcher).await.expect("logged"),
    );
    let found: Vec<_> = operations
        .iter()
        .map(|item| item.notification.as_deref())
        .collect();
    assert_eq!(found, [Some("2"), None, None, None, Some("6")]);
    let found: Vec<_> = alerts
        .iter()
        .map(|item| item.notification.as_deref())
        .collect();
    assert_eq!(found, [Some("4"), Some("4"), None, None]);
}
