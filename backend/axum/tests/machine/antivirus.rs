use crate::support::{package, Machine};
use axum::{
    body::Body,
    http::{Request, StatusCode},
};
use http_body_util::BodyExt;
use nas_os_axum::{
    apps::services::{
        antivirus::{self, LifecycleNotice, Report, ScanKind},
        nas_app_manager,
    },
    build_router,
    services::{
        database, packages, registry,
        settings::{self, Section},
    },
    AppState,
};
use serde_json::{json, Value};
use tower::ServiceExt;
async fn call(
    router: &axum::Router,
    method: &str,
    path: &str,
    input: Option<Value>,
) -> (StatusCode, Value) {
    let request = Request::builder()
        .method(method)
        .uri(path)
        .header("content-type", "application/json")
        .body(input.map_or(Body::empty(), |input| Body::from(input.to_string())))
        .expect("request");
    let response = router.clone().oneshot(request).await.expect("response");
    let status = response.status();
    let bytes = response
        .into_body()
        .collect()
        .await
        .expect("body")
        .to_bytes();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}
/// The operation in progress belongs to the process, so the tests take turns.
static TURN: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

async fn idle(db: &sqlx::SqlitePool) {
    for _ in 0..200 {
        if antivirus::status(db)
            .await
            .expect("status")
            .operation
            .phase
            .is_empty()
        {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    panic!("operation did not complete");
}
async fn task(db: &sqlx::SqlitePool, id: &str) -> String {
    let (state,): (String,) = sqlx::query_as("SELECT state FROM tasks WHERE id = ?")
        .bind(id)
        .fetch_one(db)
        .await
        .expect("task");
    state
}
#[tokio::test]
async fn antivirus_routes_install_configure_scan_notify_and_recover_without_native_machine_changes()
{
    let _turn = TURN.lock().await;
    let machine = Machine::get();
    let db = database::open_in_memory().await.expect("database");
    let router = build_router(AppState::new(db.clone()));
    let (_, defaults) = call(&router, "GET", "/api/antivirus", None).await;
    assert_eq!(defaults["settings"]["enabled"], false);
    assert_eq!(defaults["settings"]["bootScan"]["enabled"], false);
    assert_eq!(
        call(
            &router,
            "POST",
            "/api/antivirus/enabled",
            Some(json!({"enabled":true}))
        )
        .await
        .0,
        StatusCode::NO_CONTENT
    );

    assert!(antivirus::toggle(&db, true).await.is_err());
    idle(&db).await;
    assert!(antivirus::load(&db).await.expect("enabled").enabled);
    assert_eq!(task(&db, "antivirus-install").await, "done");
    assert_eq!(
        call(&router, "POST", "/api/antivirus/signatures/update", None)
            .await
            .0,
        StatusCode::NO_CONTENT
    );
    idle(&db).await;
    assert_eq!(task(&db, "antivirus-update").await, "done");
    let mut config = antivirus::load(&db).await.expect("settings");
    config.boot_scan.enabled = true;
    config.boot_scan.kind = ScanKind::Full;
    config.shutdown_scan.enabled = true;
    assert_eq!(
        call(
            &router,
            "PUT",
            "/api/antivirus/settings",
            Some(serde_json::to_value(&config).expect("settings"))
        )
        .await
        .0,
        StatusCode::OK
    );
    for found in [0, 2] {
        let report = Report {
            found,
            scanned: 10,
            ..Report::default()
        };
        std::fs::write(
            database::beside("antivirus.result.json").expect("result"),
            serde_json::to_vec(&report).expect("report"),
        )
        .expect("result file");
        assert_eq!(
            call(
                &router,
                "POST",
                "/api/antivirus/scan",
                Some(json!({"kind":"quick","paths":[]}))
            )
            .await
            .0,
            StatusCode::NO_CONTENT
        );
        idle(&db).await;
        assert_eq!(task(&db, "antivirus-scan").await, "done");
    }
    for action in ["quarantine", "restore", "delete"] {
        assert_eq!(
            call(
                &router,
                "POST",
                &format!("/api/antivirus/quarantine/{action}"),
                Some(json!({"id":"one"}))
            )
            .await
            .0,
            StatusCode::NO_CONTENT
        );
        idle(&db).await;
    }
    assert_eq!(
        call(
            &router,
            "POST",
            "/api/antivirus/quarantine/invalid",
            Some(json!({"id":"one"}))
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        call(
            &router,
            "POST",
            "/api/antivirus/scan",
            Some(json!({"kind":"file","paths":[]}))
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
    let fail = machine.root.join("fail/systemctl@nas-os-antivirus.service");
    std::fs::write(&fail, "native helper failed").expect("failure");
    let report = Report {
        updated_at: i64::MAX,
        operation_error: Some("ClamAV database error".into()),
        ..Report::default()
    };
    std::fs::write(
        database::beside("antivirus.result.json").expect("result"),
        serde_json::to_vec(&report).expect("report"),
    )
    .expect("result file");
    assert_eq!(
        call(
            &router,
            "POST",
            "/api/antivirus/scan",
            Some(json!({"kind":"quick","paths":[]}))
        )
        .await
        .0,
        StatusCode::NO_CONTENT
    );
    idle(&db).await;
    assert_eq!(
        antivirus::status(&db)
            .await
            .expect("status")
            .operation
            .error
            .as_deref(),
        Some("ClamAV database error")
    );
    assert_eq!(task(&db, "antivirus-scan").await, "failed");
    assert_eq!(
        call(
            &router,
            "PUT",
            "/api/antivirus/settings",
            Some(serde_json::to_value(&config).expect("settings"))
        )
        .await
        .0,
        StatusCode::SERVICE_UNAVAILABLE
    );
    std::fs::remove_file(&fail).expect("remove failure");
    antivirus::toggle(&db, false).await.expect("disable");
    idle(&db).await;
    assert!(!antivirus::load(&db).await.expect("disabled").enabled);
    std::fs::write(&fail, "enable helper failed").expect("failure");
    antivirus::toggle(&db, true).await.expect("start install");
    idle(&db).await;
    assert!(
        !antivirus::load(&db)
            .await
            .expect("failed enable stays disabled")
            .enabled
    );
    assert_eq!(task(&db, "antivirus-install").await, "failed");
    sqlx::query("UPDATE tasks SET state = 'running' WHERE source = 'nas-antivirus'")
        .execute(&db)
        .await
        .expect("task left by a launcher that stopped");
    std::fs::remove_file(&fail).expect("remove failure");
    let notices = vec![
        LifecycleNotice {
            at: 10,
            found: 0,
            scanned: 15,
            error: None,
        },
        LifecycleNotice {
            at: 20,
            found: 1,
            scanned: 8,
            error: None,
        },
    ];
    std::fs::write(
        database::beside("antivirus.notices.json").expect("notices"),
        serde_json::to_vec(&notices).expect("notices"),
    )
    .expect("notice file");
    antivirus::resume(db.clone()).await;
    idle(&db).await;
    for id in ["antivirus-install", "antivirus-update", "antivirus-scan"] {
        assert_eq!(task(&db, id).await, "failed", "{id}");
    }
    let before: (i64,) = sqlx::query_as("SELECT count(*) FROM notifications")
        .fetch_one(&db)
        .await
        .expect("notifications");
    antivirus::resume(db.clone()).await;
    idle(&db).await;
    let after: (i64,) = sqlx::query_as("SELECT count(*) FROM notifications")
        .fetch_one(&db)
        .await
        .expect("notifications");
    assert_eq!(before.0, after.0);
    config.enabled = true;
    settings::write(&db, Section::Antivirus, &config)
        .await
        .expect("enable saved");
    antivirus::resume(db.clone()).await;
    idle(&db).await;
    let keys: Vec<(String,)> =
        sqlx::query_as("SELECT key FROM notifications WHERE source = 'nas-antivirus'")
            .fetch_all(&db)
            .await
            .expect("notifications");
    for expected in ["antivirusClean", "antivirusThreats", "antivirusFailed"] {
        assert!(keys.iter().any(|key| key.0 == expected));
    }
    assert!(!keys.iter().any(|key| key.0 == "taskFailed"));
}

const APP: &str = "nas-antivirus";

fn request(id: &str) -> std::path::PathBuf {
    database::beside("app-packages")
        .expect("state directory")
        .join(id)
}

fn publish(machine: &Machine, version: &'static str) {
    let manifest = json!({
        "manifest_version": 1,
        "app": { "id": APP, "name": "Antivirus", "version": version },
        "permissions": { "packages": ["clamav", "clamav-freshclam"] },
    });
    let mut release = package(APP, version, &[]);
    release
        .files
        .retain(|(name, _)| !name.ends_with("nas-app.json"));
    release.files.push(("nas-app.json", manifest.to_string()));
    machine.publish("tests/nas-antivirus", release);
}

#[tokio::test]
async fn the_engine_is_installed_turned_on_and_removed_with_its_application() {
    let _turn = TURN.lock().await;
    let machine = Machine::get();
    let db = database::open_in_memory().await.expect("database");
    let packages_unit = "systemctl start nas-os-app-packages@nas-antivirus.service";
    publish(machine, "1.0.0");
    let _ = std::fs::remove_file(request(APP));

    packages::install_for_setup(&db, APP)
        .await
        .expect("installed");
    idle(&db).await;
    assert_eq!(
        std::fs::read_to_string(request(APP)).expect("request"),
        "clamav\nclamav-freshclam\n"
    );
    assert!(antivirus::load(&db).await.expect("settings").enabled);

    antivirus::toggle(&db, false).await.expect("turned off");
    idle(&db).await;
    publish(machine, "1.1.0");
    packages::install_for_setup(&db, APP)
        .await
        .expect("updated");
    idle(&db).await;
    assert!(
        !antivirus::load(&db).await.expect("settings").enabled,
        "an update leaves the choice as it is"
    );

    antivirus::toggle(&db, true).await.expect("turned on");
    assert!(nas_app_manager::uninstall(&db, APP.to_owned(), true)
        .await
        .is_err());
    assert_eq!(registry::installed(&db).await.expect("rows").len(), 1);
    idle(&db).await;

    let started = machine.calls(packages_unit).len();
    nas_app_manager::uninstall(&db, APP.to_owned(), true)
        .await
        .expect("removed");
    for _ in 0..200 {
        if machine.calls(packages_unit).len() > started {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    assert_eq!(machine.calls(packages_unit).len(), started + 1);
    assert!(!request(APP).exists());
    assert!(!antivirus::load(&db).await.expect("settings").enabled);
}

#[tokio::test]
async fn an_engine_installed_by_the_security_center_goes_on_under_its_own_application() {
    let _turn = TURN.lock().await;
    Machine::get();
    let db = database::open_in_memory().await.expect("database");
    std::fs::create_dir_all(request("")).expect("requests");
    std::fs::write(request("nas-security-center"), "clamav\nclamav-freshclam\n")
        .expect("former request");
    let config = antivirus::Settings {
        enabled: true,
        ..antivirus::Settings::default()
    };
    settings::write(&db, Section::Antivirus, &config)
        .await
        .expect("settings");

    antivirus::resume(db.clone()).await;
    idle(&db).await;

    assert!(!request("nas-security-center").exists());
    assert_eq!(
        std::fs::read_to_string(request(APP)).expect("request"),
        "clamav\nclamav-freshclam\n"
    );
    assert!(antivirus::load(&db).await.expect("settings").enabled);
    std::fs::remove_file(request(APP)).expect("cleaned");
}
