use crate::support::{Checksum, Machine, Release, COMPONENTS};
use nas_os_axum::{
    apps::services::{
        cipher,
        nas_system_settings::updates::{self, Component},
    },
    services::{database, session::Session},
    widgets::services::tasks::{self, Task, TaskState},
};
use sqlx::SqlitePool;
use std::{
    os::unix::fs::PermissionsExt,
    time::{Duration, SystemTime},
};

fn release(name: &str, version: &'static str) -> Release {
    Release {
        version,
        asset: format!("{name}-{version}-linux-x64.tar.gz"),
        files: vec![(
            "packages/cipher_installation/install.sh",
            "#!/bin/sh\n".to_owned(),
        )],
        checksum: Checksum::Right,
    }
}

/// Puts the engine on the machine at that version, or takes it away.
fn installed(machine: &Machine, version: Option<&str>) {
    let path = machine.root.join("versions/nas-cipher");
    match version {
        Some(version) => {
            std::fs::write(&path, format!("#!/bin/sh\necho nas-cipher {version}\n"))
                .expect("engine");
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755))
                .expect("executable");
        }
        None => {
            let _ = std::fs::remove_file(path);
        }
    }
}

/// A reason of the helper, written at the time given.
fn reason(machine: &Machine, text: &str, written: SystemTime) {
    let path = machine.root.join("cipher-status");
    std::fs::write(&path, text).expect("status");
    std::fs::File::options()
        .write(true)
        .open(&path)
        .and_then(|file| file.set_modified(written))
        .expect("modified");
}

async fn finished(db: &SqlitePool, id: &str) -> Task {
    for _ in 0..200 {
        let task = tasks::get(db, id).await.expect("task");
        if task.state != TaskState::Running {
            return task;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("the task {id} did not finish");
}

#[tokio::test]
async fn installs_turns_on_and_off_and_removes_the_engine() {
    let machine = Machine::get();
    let _components = COMPONENTS.lock().await;
    let db = database::open_in_memory().await.expect("database");
    installed(machine, None);
    machine.publish("tests/nas-cipher", release("nas-cipher", "0.1.0"));

    let task = cipher::install(&db).await.expect("started");
    assert_eq!(finished(&db, &task).await.state, TaskState::Done);
    assert!(!machine
        .calls("systemctl start nas-os-cipher@install.service")
        .is_empty());
    assert!(database::beside("cipher-update.tar")
        .expect("archive")
        .is_file());
    let status = cipher::status().await;
    assert!(status.available && !status.installed && !status.running);
    assert!(status.operation.phase.is_empty() && status.operation.error.is_none());

    installed(machine, Some("0.1.0"));
    assert!(cipher::install(&db).await.is_err());
    let status = cipher::status().await;
    assert!(status.installed && !status.enabled);
    assert_eq!(status.version.as_deref(), Some("0.1.0"));

    cipher::toggle(false).await.expect("turned off");
    assert!(!machine
        .calls("systemctl start nas-os-cipher@disable.service")
        .is_empty());

    let unit = "nas-os-cipher@enable.service";
    machine.fail_unit(unit, Some("Job failed"));
    reason(
        machine,
        "an old reason",
        SystemTime::now() - Duration::from_secs(60),
    );
    let refused = cipher::toggle(true).await.unwrap_err();
    assert!(refused.1.contains("Job failed"), "{}", refused.1);
    reason(
        machine,
        "the encryption engine did not start\n",
        SystemTime::now() + Duration::from_secs(60),
    );
    let refused = cipher::toggle(true).await.unwrap_err();
    assert_eq!(refused.1, "the encryption engine did not start");
    assert_eq!(
        cipher::status().await.operation.error.as_deref(),
        Some("the encryption engine did not start")
    );
    machine.fail_unit(unit, None);
    let _ = std::fs::remove_file(machine.root.join("cipher-status"));

    cipher::remove().await.expect("removed");
    assert!(!machine
        .calls("systemctl start nas-os-cipher@remove.service")
        .is_empty());
    installed(machine, None);
}

#[tokio::test]
async fn updates_the_engine_alone_without_restarting_the_nas() {
    let machine = Machine::get();
    let _components = COMPONENTS.lock().await;
    let db = database::open_in_memory().await.expect("database");
    installed(machine, Some("0.1.0"));
    machine.publish(
        "tests/nas-launcher",
        release("nas-os", env!("CARGO_PKG_VERSION")),
    );
    machine.publish("tests/nas-gateway", release("nas-gateway", "0.1.0"));
    machine.publish("tests/nas-wizard", release("nas-wizard", "0.1.0"));
    machine.publish("tests/nas-cipher", release("nas-cipher", "0.2.0"));
    let handed_over = machine
        .calls("systemctl start --no-block nas-os-update.service")
        .len();

    let session = Session::default();
    let found = updates::check(&db, &session).await.expect("checked");
    let available: Vec<_> = found
        .components
        .iter()
        .filter_map(|update| Some((update.component, update.available_version.clone()?)))
        .collect();
    assert_eq!(available, [(Component::Cipher, "0.2.0".to_owned())]);

    let task = updates::install_updates(&db, &mut *session.0.write().await)
        .await
        .expect("started");
    assert_eq!(finished(&db, &task).await.state, TaskState::Done);
    assert!(!machine
        .calls("systemctl start nas-os-cipher@update.service")
        .is_empty());
    assert_eq!(
        machine
            .calls("systemctl start --no-block nas-os-update.service")
            .len(),
        handed_over
    );

    let unit = "nas-os-cipher@update.service";
    machine.fail_unit(unit, Some("the previous one is back"));
    let task = updates::install_updates(&db, &mut *session.0.write().await)
        .await
        .expect("started");
    let failed = finished(&db, &task).await;
    assert_eq!(failed.state, TaskState::Failed);
    assert!(
        failed.detail.contains("the previous one is back"),
        "{}",
        failed.detail
    );
    machine.fail_unit(unit, None);

    installed(machine, Some("0.2.0"));
    let after = updates::state(&db, &*session.0.read().await).await;
    assert!(after
        .components
        .iter()
        .all(|update| update.available_version.is_none()));
    assert!(updates::install_updates(&db, &mut *session.0.write().await)
        .await
        .is_err());
    installed(machine, None);
}
