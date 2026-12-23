use super::*;
use crate::services::performance::alerts::AlertKind;
use std::{fs, path::Path};
use tokio::{io::AsyncWriteExt, net::TcpListener};

fn folder(name: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!("nas-trace-run-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&path);
    fs::create_dir_all(&path).expect("folder");
    path
}

fn unit(path: &Path, current: u64, usage: u64, kills: u64) {
    fs::create_dir_all(path).expect("unit");
    fs::write(path.join("memory.current"), current.to_string()).expect("current");
    fs::write(path.join("memory.stat"), "file 0\n").expect("stat");
    fs::write(path.join("cpu.stat"), format!("usage_usec {usage}\n")).expect("cpu");
    fs::write(path.join("memory.events"), format!("oom_kill {kills}\n")).expect("events");
}

fn machine(proc_root: &Path, available_kib: u64, busy: u64, all: u64) {
    fs::write(
        proc_root.join("meminfo"),
        format!("MemTotal: 1000000 kB\nMemAvailable: {available_kib} kB\nSwapTotal: 0 kB\nSwapFree: 0 kB\n"),
    )
    .expect("meminfo");
    fs::write(
        proc_root.join("stat"),
        format!(
            "cpu  {busy} 0 0 {} 0 0 0 0\ncpu0 1 0 0 1 0 0 0 0\n",
            all - busy
        ),
    )
    .expect("stat");
}

/// A port nothing listens on.
async fn closed() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("port");
    listener.local_addr().expect("address").to_string()
}

/// A server that answers every request with an empty page.
async fn answering() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("port");
    let address = listener.local_addr().expect("address").to_string();
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let _ = stream
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n")
                .await;
        }
    });
    address
}

#[test]
fn reads_the_systemd_state_of_every_unit() {
    let text = "Id=nas-os.service\nNRestarts=2\nActiveEnterTimestamp=@1766400000\n\nId=smbd.service\nActiveEnterTimestamp=\nNRestarts=0\n";
    let shown = parse_show(text);
    assert_eq!(shown["nas-os.service"], (Some(1_766_400_000_000), 2));
    assert_eq!(shown["smbd.service"], (None, 0));
    assert!(parse_show("NRestarts=1\n").is_empty());
}

#[test]
fn shows_the_values_of_an_alert_with_their_unit() {
    assert_eq!(shown(AlertKind::MemoryGrowth, 3 * 1024 * 1024), "3 MB");
    assert_eq!(shown(AlertKind::OperationSlow, 125_000), "2 min");
    assert_eq!(shown(AlertKind::OperationSlow, 9_000), "9 s");
    assert_eq!(shown(AlertKind::Unresponsive, 3), "3 min");
    assert_eq!(shown(AlertKind::OutOfMemory, 2), "2");
    assert_eq!(shown(AlertKind::Cpu, 91), "91%");
}

#[test]
fn averages_the_readings_of_a_minute_and_measures_the_processor() {
    let cgroups = folder("sampler-cgroups");
    let proc_root = folder("sampler-proc");
    let launcher = cgroups.join("system.slice/nas-os.service");
    unit(&launcher, 100, 0, 0);
    machine(&proc_root, 900_000, 0, 1000);
    let mut sampler = Sampler::new(cgroups.clone(), proc_root.clone());
    sampler.read(0);
    unit(&launcher, 300, 5_000_000, 0);
    machine(&proc_root, 800_000, 500, 2000);
    sampler.read(10_000_000);

    let samples = sampler.take();
    let find = |id: &str| {
        samples
            .iter()
            .find(|(sample, _)| sample.unit == id)
            .cloned()
            .expect(id)
    };
    let (launcher, state) = find("launcher");
    assert_eq!((launcher.memory, launcher.memory_max), (200, 300));
    assert_eq!(launcher.cpu, 5000, "half of the one core for ten seconds");
    assert_eq!(state.cpu_time_ms, 5000);
    let (machine, state) = find("machine");
    assert_eq!(machine.kind, Kind::Machine);
    assert_eq!(machine.memory_max, 200_000 * 1024);
    assert_eq!(machine.cpu, 5000);
    assert_eq!(state.capacity, Some(1_000_000 * 1024));
    assert!(samples.iter().any(|(sample, _)| sample.unit == "swap"));
    assert!(samples.iter().any(|(sample, _)| sample.unit == "other"));
    assert_eq!(sampler.unit_of("launcher"), Some("nas-os.service"));
    assert!(sampler.take().is_empty(), "the next minute starts empty");
    let _ = fs::remove_dir_all(cgroups);
    let _ = fs::remove_dir_all(proc_root);
}

#[tokio::test]
async fn writes_the_minutes_reads_the_operations_and_notifies_the_alerts() {
    let cgroups = folder("minute-cgroups");
    let proc_root = folder("minute-proc");
    let app =
        cgroups.join("system.slice/system-nas\\x2dapp.slice/nas-app@nas-file-manager.service");
    unit(&app, 1000, 0, 0);
    machine(&proc_root, 900_000, 0, 1000);
    let store = store::open(&folder("minute-store").join("trace.db"))
        .await
        .expect("store");
    let launcher = database::open_in_memory().await.expect("launcher");
    let mut trace = Trace::new(
        store.clone(),
        launcher.clone(),
        cgroups.clone(),
        proc_root.clone(),
    );
    let down = closed().await;
    trace.probing(&down, &answering().await);

    let at = 1_000 * HOUR_MS;
    trace.read(0);
    trace.minute(at).await.expect("first minute");
    let units = store::units(&store).await.expect("units");
    assert!(units
        .iter()
        .any(|unit| unit.unit == "nas-file-manager" && unit.memory == 1000));
    assert_eq!(
        store::cursor(&store, "tasks").await.expect("cursor"),
        Some(at)
    );

    for (index, duration) in [1000, 1100, 900, 20_000].into_iter().enumerate() {
        sqlx::query(
            "INSERT INTO tasks (id, source, name, state, created_at, updated_at)
             VALUES (?, 'nas-backup-manager', 'Backup', 'done', ?, ?)",
        )
        .bind(format!("run-{index}"))
        .bind(at + 1)
        .bind(at + 1 + duration + index as i64)
        .execute(&launcher)
        .await
        .expect("task");
    }
    unit(&app, 1000, 0, 1);
    trace.read(10_000_000);
    trace.minute(at + MINUTE_MS).await.expect("second minute");
    assert_eq!(
        store::operations(&store, 10)
            .await
            .expect("operations")
            .len(),
        4
    );

    trace.read(20_000_000);
    trace.probing(&answering().await, &down);
    trace
        .minute(at + 2 * MINUTE_MS)
        .await
        .expect("third minute");

    let raised: Vec<String> = store::alerts(&store, 10)
        .await
        .expect("alerts")
        .into_iter()
        .map(|alert| format!("{} {}", alert.unit, alert.kind))
        .collect();
    assert!(
        raised.contains(&"nas-file-manager outOfMemory".to_owned()),
        "{raised:?}"
    );
    assert!(
        raised.contains(&"nas-backup-manager operationSlow".to_owned()),
        "{raised:?}"
    );
    assert!(
        raised.contains(&"launcher unresponsive".to_owned()),
        "{raised:?}"
    );

    let keys: Vec<(String, String)> =
        sqlx::query_as("SELECT key, source FROM notifications ORDER BY id")
            .fetch_all(&launcher)
            .await
            .expect("notifications");
    assert!(keys.contains(&("performanceOutOfMemory".into(), "nas-system-monitor".into())));
    assert!(keys.contains(&(
        "performanceOperationSlow".into(),
        "nas-system-monitor".into()
    )));
    assert!(keys.contains(&(
        "performanceUnresponsive".into(),
        "nas-system-monitor".into()
    )));

    unit(&app, 1000, 0, 2);
    trace.read(30_000_000);
    trace
        .minute(at + 3 * MINUTE_MS)
        .await
        .expect("fourth minute");
    let again: (i64,) = sqlx::query_as(
        "SELECT COUNT(*) FROM alerts WHERE unit = 'nas-file-manager' AND kind = 'outOfMemory'",
    )
    .fetch_one(&store)
    .await
    .expect("count");
    assert_eq!(again.0, 1, "once an hour for the same cause");
    let _ = fs::remove_dir_all(cgroups);
    let _ = fs::remove_dir_all(proc_root);
}

#[tokio::test]
async fn an_excluded_application_never_makes_an_alert_and_quiet_settings_do_not_notify() {
    let cgroups = folder("quiet-cgroups");
    let proc_root = folder("quiet-proc");
    let excluded =
        cgroups.join("system.slice/system-nas\\x2dapp.slice/nas-app@nas-picture-manager.service");
    let quiet =
        cgroups.join("system.slice/system-nas\\x2dapp.slice/nas-app@nas-text-editor.service");
    unit(&excluded, 10, 0, 0);
    unit(&quiet, 10, 0, 0);
    machine(&proc_root, 900_000, 0, 1000);
    let store = store::open(&folder("quiet-store").join("trace.db"))
        .await
        .expect("store");
    store::save_settings(
        &store,
        &Settings {
            memory: false,
            excluded: vec!["nas-picture-manager".into()],
            ..Settings::default()
        },
    )
    .await
    .expect("settings");
    let launcher = database::open_in_memory().await.expect("launcher");
    let mut trace = Trace::new(
        store.clone(),
        launcher.clone(),
        cgroups.clone(),
        proc_root.clone(),
    );
    let up = answering().await;
    trace.probing(&up, &up);
    let at = 2_000 * HOUR_MS;
    trace.read(0);
    trace.minute(at).await.expect("first");
    unit(&excluded, 10, 0, 1);
    unit(&quiet, 10, 0, 1);
    trace.read(10_000_000);
    trace.minute(at + MINUTE_MS).await.expect("second");

    let alerts = store::alerts(&store, 10).await.expect("alerts");
    assert_eq!(alerts.len(), 1);
    assert_eq!(alerts[0].unit, "nas-text-editor");
    assert!(!alerts[0].notified);
    let notifications: (i64,) = sqlx::query_as("SELECT COUNT(*) FROM notifications")
        .fetch_one(&launcher)
        .await
        .expect("count");
    assert_eq!(notifications.0, 0);
    let _ = fs::remove_dir_all(cgroups);
    let _ = fs::remove_dir_all(proc_root);
}

#[tokio::test]
async fn folds_the_hours_a_pause_of_the_service_skipped() {
    let cgroups = folder("pause-cgroups");
    let proc_root = folder("pause-proc");
    machine(&proc_root, 900_000, 0, 1000);
    let store = store::open(&folder("pause-store").join("trace.db"))
        .await
        .expect("store");
    let launcher = database::open_in_memory().await.expect("launcher");
    let mut trace = Trace::new(store.clone(), launcher, cgroups.clone(), proc_root.clone());
    let up = answering().await;
    trace.probing(&up, &up);
    let hour = 3_000 * HOUR_MS;

    trace.read(0);
    trace
        .minute(hour + 57 * MINUTE_MS)
        .await
        .expect("before the pause");
    trace.read(10_000_000);
    trace
        .minute(hour + 2 * HOUR_MS + 5 * MINUTE_MS)
        .await
        .expect("after the pause");
    let folded = store::series(&store, "machine", true, 0)
        .await
        .expect("hours");
    assert_eq!(
        folded.iter().map(|point| point.at).collect::<Vec<_>>(),
        [hour]
    );
    assert_eq!(
        store::cursor(&store, "hours").await.expect("cursor"),
        Some(hour + 2 * HOUR_MS)
    );

    trace.read(20_000_000);
    trace
        .minute(hour + 2 * HOUR_MS + 6 * MINUTE_MS)
        .await
        .expect("same hour");
    assert_eq!(
        store::series(&store, "machine", true, 0)
            .await
            .expect("hours")
            .len(),
        1
    );
    let _ = fs::remove_dir_all(cgroups);
    let _ = fs::remove_dir_all(proc_root);
}
