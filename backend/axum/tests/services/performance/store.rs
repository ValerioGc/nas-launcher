use super::*;
use crate::services::performance::alerts::AlertKind;

async fn pool(name: &str) -> SqlitePool {
    let dir = std::env::temp_dir().join(format!("nas-trace-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    open(&dir.join("trace.db")).await.expect("database")
}

fn sample(unit: &str, memory: u64, memory_max: u64, cpu: u64) -> (Sample, UnitState) {
    (
        Sample {
            unit: unit.to_owned(),
            kind: Kind::App,
            memory,
            memory_max,
            cpu,
            cpu_max: cpu,
        },
        UnitState {
            restarts: 1,
            cpu_time_ms: 40,
            response_ms: Some(3),
            ..UnitState::default()
        },
    )
}

#[tokio::test]
async fn keeps_valid_settings_and_falls_back_to_the_defaults() {
    let pool = pool("settings").await;
    assert_eq!(settings(&pool).await, Settings::default());
    let changed = Settings {
        cpu: false,
        ..Settings::default()
    };
    save_settings(&pool, &changed).await.expect("saved");
    assert_eq!(settings(&pool).await, changed);
    sqlx::query("UPDATE settings SET value = '{\"broken\":true}'")
        .execute(&pool)
        .await
        .expect("broken");
    assert_eq!(settings(&pool).await, Settings::default());
}

#[tokio::test]
async fn writes_the_minutes_keeps_the_highest_memory_and_folds_the_hours() {
    let pool = pool("minutes").await;
    let peaks = write_minute(&pool, HOUR_MS, &[sample("app", 100, 150, 500)])
        .await
        .expect("first");
    assert_eq!(
        peaks,
        [NewPeak {
            unit: "app".into(),
            before: 0,
            now: 150
        }]
    );
    let peaks = write_minute(&pool, HOUR_MS + MINUTE_MS, &[sample("app", 300, 400, 1500)])
        .await
        .expect("second");
    assert_eq!(peaks[0].before, 150);
    assert!(
        write_minute(&pool, HOUR_MS + 2 * MINUTE_MS, &[sample("app", 50, 60, 0)])
            .await
            .expect("third")
            .is_empty()
    );

    let units = units(&pool).await.expect("units");
    assert_eq!(units.len(), 1);
    assert_eq!(units[0].memory, 50);
    assert_eq!(
        units[0].peak,
        Peak {
            value: 400,
            at: HOUR_MS + MINUTE_MS
        }
    );
    assert_eq!((units[0].restarts, units[0].response_ms), (1, Some(3)));

    roll_hour(&pool, HOUR_MS).await.expect("rolled");
    let hourly = series(&pool, "app", true, 0).await.expect("hours");
    assert_eq!(
        hourly,
        [Point {
            at: HOUR_MS,
            memory: 150,
            memory_max: 400,
            cpu: 666,
            cpu_max: 1500
        }]
    );
    let minutes = series(&pool, "app", false, HOUR_MS + MINUTE_MS)
        .await
        .expect("minutes");
    assert_eq!(minutes.len(), 2);
    let recent = recent(&pool, "app", 2).await.expect("recent");
    assert_eq!(
        recent.iter().map(|point| point.memory).collect::<Vec<_>>(),
        [300, 50]
    );
    let memory = hourly_memory(&pool, "app", 0, 2 * HOUR_MS)
        .await
        .expect("hourly");
    assert_eq!(memory, [150]);

    let peaks = peaks_since(&pool, HOUR_MS + 2 * MINUTE_MS)
        .await
        .expect("peaks");
    assert_eq!(peaks["app"].value, 60);
    let peaks = peaks_since(&pool, 0).await.expect("peaks");
    assert_eq!(
        peaks["app"],
        Peak {
            value: 400,
            at: HOUR_MS + MINUTE_MS
        }
    );
}

#[tokio::test]
async fn prunes_what_the_history_no_longer_keeps() {
    let pool = pool("prune").await;
    let now = 40 * DAY_MS;
    write_minute(&pool, now - 2 * DAY_MS, &[sample("old", 1, 1, 0)])
        .await
        .expect("old");
    write_minute(&pool, now - MINUTE_MS, &[sample("new", 1, 1, 0)])
        .await
        .expect("new");
    add_requests(
        &pool,
        now - 2 * DAY_MS,
        &[("app".into(), Requests::default())],
    )
    .await
    .expect("requests");
    prune(&pool, now).await.expect("pruned");
    assert!(series(&pool, "old", false, 0)
        .await
        .expect("old")
        .is_empty());
    assert_eq!(series(&pool, "new", false, 0).await.expect("new").len(), 1);
    assert!(requests_since(&pool, 0).await.expect("requests").is_empty());
    assert_eq!(
        units(&pool).await.expect("units").len(),
        2,
        "seen within a month"
    );
    prune(&pool, now + 31 * DAY_MS).await.expect("pruned later");
    assert!(units(&pool).await.expect("units").is_empty());
}

#[tokio::test]
async fn sums_the_requests_of_every_application() {
    let pool = pool("requests").await;
    let minute = |count, slow, max_ms| Requests {
        count,
        slow,
        failed: 1,
        total_ms: count * 10,
        max_ms,
    };
    add_requests(&pool, MINUTE_MS, &[("app".into(), minute(10, 1, 50))])
        .await
        .expect("one");
    add_requests(&pool, MINUTE_MS, &[("app".into(), minute(5, 2, 900))])
        .await
        .expect("same");
    add_requests(&pool, 2 * MINUTE_MS, &[("app".into(), minute(5, 0, 20))])
        .await
        .expect("two");
    let rows = requests_since(&pool, 0).await.expect("rows");
    assert_eq!(
        rows,
        [(
            "app".to_owned(),
            Requests {
                count: 20,
                slow: 3,
                failed: 3,
                total_ms: 200,
                max_ms: 900
            }
        )]
    );
    assert_eq!(totals(&rows)[0].slow, 3);
    assert_eq!(
        requests_since(&pool, 2 * MINUTE_MS).await.expect("later")[0]
            .1
            .count,
        5
    );
}

#[tokio::test]
async fn records_operations_alerts_and_cursors() {
    let pool = pool("operations").await;
    let operation = |task: &str, duration_ms, outcome: &str| Operation {
        task: task.into(),
        source: "nas-backup-manager".into(),
        name: "Backup".into(),
        started_at: 1,
        duration_ms,
        outcome: outcome.into(),
        detail: String::new(),
        notification: None,
    };
    assert!(add_operation(&pool, &operation("a", 100, "done"), 10)
        .await
        .expect("a")
        .is_empty());
    add_operation(&pool, &operation("b", 999, "failed"), 10)
        .await
        .expect("b");
    let earlier = add_operation(&pool, &operation("c", 300, "done"), 10)
        .await
        .expect("c");
    assert_eq!(earlier, [100], "failed runs are not a measure");
    assert_eq!(operations(&pool, 2).await.expect("list")[0].task, "c");
    let from = |task: &str, source: &str, outcome: &str, detail: &str| Operation {
        source: source.into(),
        detail: detail.into(),
        ..operation(task, 5, outcome)
    };
    for item in [
        from("install", "nas-app-manager", "done", "version 1.0.0"),
        from("refused", "nas-app-manager", "failed", "no space left"),
        from("silent", "nas-file-manager", "done", ""),
        from("restore", "nas-file-manager", "done", "12 file"),
    ] {
        add_operation(&pool, &item, 10).await.expect("operation");
    }
    let shown: Vec<(String, String)> = operations(&pool, 10)
        .await
        .expect("list")
        .into_iter()
        .map(|item| (item.task, item.detail))
        .collect();
    assert_eq!(
        shown[..2],
        [
            ("restore".to_owned(), "12 file".to_owned()),
            ("refused".to_owned(), "no space left".to_owned()),
        ],
        "an operation that says nothing is not shown"
    );
    assert_eq!(shown.len(), 5, "and the backups are always shown");

    let alert = Alert::new("app", AlertKind::Cpu, 91, 80);
    assert_eq!(last_alert(&pool, "app", "cpu").await.expect("none"), None);
    add_alert(&pool, 10, &alert, false, &[])
        .await
        .expect("quiet");
    assert_eq!(
        last_notified(&pool, "app", "cpu").await.expect("none"),
        None
    );
    let process = ProcessUse {
        pid: 4,
        name: "worker".into(),
        memory: 9,
        cpu_time_ms: 2,
    };
    add_alert(&pool, 20, &alert, true, std::slice::from_ref(&process))
        .await
        .expect("loud");
    assert_eq!(
        last_alert(&pool, "app", "cpu").await.expect("last"),
        Some(20)
    );
    assert_eq!(
        last_notified(&pool, "app", "cpu").await.expect("notified"),
        Some(20)
    );
    let listed = alerts(&pool, 5).await.expect("alerts");
    assert_eq!(listed.len(), 2);
    assert!(listed[0].notified);
    assert_eq!(listed[0].processes, [process]);

    assert_eq!(cursor(&pool, "tasks").await.expect("cursor"), None);
    set_cursor(&pool, "tasks", 5).await.expect("set");
    set_cursor(&pool, "tasks", 7).await.expect("moved");
    assert_eq!(cursor(&pool, "tasks").await.expect("cursor"), Some(7));

    save_settings(&pool, &Settings::default())
        .await
        .expect("settings");
    clear(&pool).await.expect("cleared");
    assert!(alerts(&pool, 5).await.expect("alerts").is_empty());
    assert!(operations(&pool, 5).await.expect("operations").is_empty());
    assert_eq!(cursor(&pool, "tasks").await.expect("cursor"), None);
    let kept: (i64,) = sqlx::query_as("SELECT COUNT(*) FROM settings")
        .fetch_one(&pool)
        .await
        .expect("settings");
    assert_eq!(kept.0, 1);
}
