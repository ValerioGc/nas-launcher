use super::*;
use crate::services::database;
use axum::{
    extract::{Path, State as Shared},
    routing::{delete, get, post},
    Json, Router,
};
use serde_json::json;
use std::sync::{
    atomic::{AtomicBool, AtomicU32, Ordering},
    Arc, OnceLock,
};

const OWNER: &str = "nas-backup-manager";

#[derive(Default)]
struct Engine {
    polls: AtomicU32,
    missed: AtomicU32,
    cancelled: AtomicBool,
    last: std::sync::Mutex<Value>,
    keys: std::sync::Mutex<Value>,
}

static ENGINE: OnceLock<Arc<Engine>> = OnceLock::new();

fn report(id: u64, state: &str, done: usize, failures: Value) -> Value {
    json!({
        "id": id, "action": "seal", "state": state, "files_total": 2, "files_done": done,
        "bytes_total": 200, "bytes_done": done * 100, "skipped": 0, "written": [],
        "failures": failures,
    })
}

async fn engine_job(Shared(engine): Shared<Arc<Engine>>, Path(id): Path<u64>) -> Response {
    let unknown = (StatusCode::NOT_FOUND, Json(json!({ "error": "not_found" })));
    match id {
        9 if engine.missed.fetch_add(1, Ordering::SeqCst) < 1 => return unknown.into_response(),
        10 => return unknown.into_response(),
        _ => {}
    }
    Json(match id {
        7 if engine.polls.fetch_add(1, Ordering::SeqCst) < 1 => report(7, "running", 1, json!([])),
        7 => report(7, "done", 2, json!([])),
        8 if engine.cancelled.load(Ordering::SeqCst) => report(8, "cancelled", 1, json!([])),
        8 => report(8, "running", 1, json!([])),
        _ => report(
            id,
            "done",
            1,
            json!([{ "path": "/srv/storage/b", "error": "target_exists" }]),
        ),
    })
    .into_response()
}

async fn start(Shared(engine): Shared<Arc<Engine>>, Json(body): Json<Value>) -> impl IntoResponse {
    let id = body["paths"][0]
        .as_str()
        .map_or(7, |path| path.len() as u64);
    *engine.last.lock().expect("lock") = body;
    (
        StatusCode::ACCEPTED,
        Json(report(id, "running", 0, json!([]))),
    )
}

/// A fake engine on its socket, shared by every test of this module.
fn engine() -> Arc<Engine> {
    ENGINE
        .get_or_init(|| {
            let engine = Arc::new(Engine::default());
            let folder = std::env::temp_dir().join(format!("nas-cipher-fake-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&folder);
            std::fs::create_dir_all(&folder).expect("socket folder");
            let path = folder.join("cipher.sock");
            unsafe { std::env::set_var("NAS_CIPHER_SOCKET", &path) };
            let served = engine.clone();
            let (ready, wait) = std::sync::mpsc::channel();
            std::thread::spawn(move || {
                let runtime = tokio::runtime::Runtime::new().expect("runtime");
                runtime.block_on(async move {
                    let listener = tokio::net::UnixListener::bind(&path).expect("socket");
                    let router = Router::new()
                        .route("/status", get(|| async { Json(json!({ "active": true, "recovery": "ABCD", "rules": ["nas-backup-manager-b1", "gone-app-x"] })) }))
                        .route("/rules/{id}", delete(|Shared(engine): Shared<Arc<Engine>>, Path(id): Path<String>, Json(body): Json<Value>| async move {
                            *engine.keys.lock().expect("lock") = json!({ "removed": id, "body": body });
                            StatusCode::NO_CONTENT
                        }))
                        .route("/keys/{name}/password", post(|Shared(engine): Shared<Arc<Engine>>, Path(name): Path<String>, Json(body): Json<Value>| async move {
                            *engine.keys.lock().expect("lock") = json!({ "changed": name, "body": body });
                            StatusCode::NO_CONTENT
                        }))
                        .route("/activate", post(|Json(body): Json<Value>| async move {
                            (StatusCode::CREATED, Json(json!({ "length": body["password"].as_str().map(str::len) })))
                        }))
                        .route("/keys/default/key-file", get(|| async {
                            ([(header::CONTENT_TYPE, "application/pgp-keys")], "KEY")
                        }))
                        .route("/remembered", delete(|| async { StatusCode::NO_CONTENT }))
                        .route("/jobs", post(start))
                        .route("/jobs/{id}", get(engine_job).delete(|Shared(engine): Shared<Arc<Engine>>, Path(id): Path<u64>| async move {
                            if id == 8 {
                                engine.cancelled.store(true, Ordering::SeqCst);
                            }
                            StatusCode::NO_CONTENT
                        }))
                        .with_state(served);
                    ready.send(()).expect("ready");
                    axum::serve(listener, router).await.expect("engine");
                });
            });
            wait.recv().expect("engine started");
            engine
        })
        .clone()
}

async fn settled(db: &SqlitePool, id: &str) -> tasks::Task {
    for _ in 0..100 {
        let task = tasks::get(db, id).await.expect("task");
        if !task.state.active() {
            return task;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("the task {id} did not finish");
}

#[test]
fn keeps_the_rules_of_each_application_apart() {
    assert_eq!(
        rule_key(OWNER, "daily").expect("valid"),
        "nas-backup-manager-daily"
    );
    for rule in ["", "-x", "Daily", "a/b", "a_b", &"x".repeat(33)] {
        assert!(rule_key(OWNER, rule).is_err(), "{rule}");
    }
    assert!(rule_key(&"a".repeat(40), "rule-of-twenty-chars").is_err());
}

#[test]
fn points_a_rule_lock_at_the_key_of_the_application() {
    let sealed = scoped(
        OWNER,
        json!({ "action": "seal", "paths": ["/srv/storage/a"], "lock": { "kind": "rule", "id": "daily" } }),
    )
    .expect("scoped");
    assert_eq!(sealed["lock"]["id"], "nas-backup-manager-daily");

    let default = json!({ "action": "seal", "paths": [], "lock": { "kind": "default" } });
    assert_eq!(scoped(OWNER, default.clone()).expect("scoped"), default);
    assert!(scoped(OWNER, json!({ "action": "erase" })).is_err());
    let copied = scoped(
        OWNER,
        json!({ "action": "copy", "copies": [], "lock": { "kind": "rule", "id": "daily" } }),
    )
    .expect("scoped");
    assert_eq!(copied["lock"]["id"], "nas-backup-manager-daily");
    assert!(scoped(
        OWNER,
        json!({ "action": "seal", "lock": { "kind": "rule" } })
    )
    .is_err());
}

#[test]
fn finds_the_application_a_rule_key_belongs_to() {
    let apps = vec![
        ("nas-backup".to_owned(), "Backup".to_owned()),
        ("nas-backup-manager".to_owned(), "Backup Manager".to_owned()),
    ];
    assert_eq!(
        owner_of("nas-backup-manager-b1", &apps).map(|(id, _)| id.as_str()),
        Some("nas-backup-manager")
    );
    assert_eq!(
        owner_of("nas-backup-x", &apps).map(|(id, _)| id.as_str()),
        Some("nas-backup")
    );
    assert_eq!(owner_of("nas-backup-", &apps), None);
    assert_eq!(owner_of("other-x", &apps), None);
}

#[tokio::test]
async fn lists_removes_and_changes_the_keys_of_rules() {
    let engine = engine();
    let apps = vec![("nas-backup-manager".to_owned(), "Backup Manager".to_owned())];
    let keys = rule_keys(&apps).await.expect("keys");
    assert_eq!(
        keys,
        vec![
            RuleKey {
                key: "nas-backup-manager-b1".into(),
                app: Some("nas-backup-manager".into()),
                name: Some("Backup Manager".into()),
            },
            RuleKey {
                key: "gone-app-x".into(),
                app: None,
                name: None,
            },
        ]
    );

    let password = || PasswordRequest {
        password: "a long rule password".into(),
    };
    for key in ["", "-x", "A", "a/b", &"x".repeat(60)] {
        assert!(remove_rule_key(key, password()).await.is_err(), "{key}");
    }
    let removed = remove_rule_key("gone-app-x", password())
        .await
        .expect("removed");
    assert_eq!(removed.status, StatusCode::NO_CONTENT);
    assert_eq!(
        *engine.keys.lock().expect("lock"),
        json!({ "removed": "gone-app-x", "body": { "password": "a long rule password" } })
    );

    let change = PasswordChange {
        current: "a long rule password".into(),
        new: "another rule password".into(),
    };
    let changed = change_rule_password(OWNER, "b1", change)
        .await
        .expect("changed");
    assert_eq!(changed.status, StatusCode::NO_CONTENT);
    assert_eq!(
        engine.keys.lock().expect("lock")["changed"],
        "rule-nas-backup-manager-b1"
    );
    let empty = PasswordChange {
        current: String::new(),
        new: "another rule password".into(),
    };
    assert!(change_rule_password(OWNER, "b1", empty).await.is_err());
}

#[test]
fn describes_an_operation_for_the_widget() {
    let running: Report =
        serde_json::from_value(report(1, "running", 1, json!([]))).expect("report");
    assert_eq!(running.name(), "Encrypt files");
    assert_eq!(running.detail(), "1 of 2 files");
    assert_eq!(running.progress(), Some(50));

    let mut empty = running;
    empty.action = "open".into();
    empty.bytes_total = 0;
    assert_eq!(empty.name(), "Decrypt files");
    assert_eq!(empty.progress(), None);

    let done: Report = serde_json::from_value(report(1, "done", 2, json!([]))).expect("report");
    assert_eq!(outcome(&done).0, TaskState::Done);
    let stopped: Report =
        serde_json::from_value(report(1, "cancelled", 1, json!([]))).expect("report");
    assert_eq!(outcome(&stopped).0, TaskState::Cancelled);
    let failed: Report = serde_json::from_value(report(
        1,
        "done",
        2,
        json!([{ "path": "/srv/storage/a", "error": "wrong_password" }]),
    ))
    .expect("report");
    let (state, detail) = outcome(&failed);
    assert_eq!(state, TaskState::Failed);
    assert_eq!(
        detail,
        "1 of 2 files not processed, the first because of wrong_password"
    );
}

#[test]
fn refuses_secrets_and_paths_out_of_bounds() {
    assert!(secret("").is_err());
    assert!(secret(&"x".repeat(MAX_SECRET + 1)).is_err());
    assert!(secret("a long enough password").is_ok());
    assert!(path("relative").is_err());
    assert!(path(&format!("/{}", "x".repeat(MAX_PATH))).is_err());
    assert!(path("/srv/storage/a").is_ok());
}

#[test]
fn passes_the_answer_of_the_engine_on_as_it_is() {
    let typed = Answer {
        status: StatusCode::OK,
        kind: Some(HeaderValue::from_static("application/pgp-keys")),
        body: Bytes::from_static(b"KEY"),
    }
    .into_response();
    assert_eq!(
        typed.headers()[header::CONTENT_TYPE],
        "application/pgp-keys"
    );

    let empty = Answer {
        status: StatusCode::NO_CONTENT,
        kind: None,
        body: Bytes::new(),
    }
    .into_response();
    assert_eq!(empty.status(), StatusCode::NO_CONTENT);
    assert!(!empty.headers().contains_key(header::CONTENT_TYPE));
}

#[tokio::test]
async fn reads_the_state_of_the_engine_and_forwards_the_security_center() {
    engine();
    let status = status().await;
    assert!(status.running && status.active);
    assert_eq!(status.recovery.as_deref(), Some("ABCD"));
    assert!(status.operation.phase.is_empty());

    let activated = activate(PasswordRequest {
        password: "a long enough password".into(),
    })
    .await
    .expect("forwarded");
    assert_eq!(activated.status, StatusCode::CREATED);
    assert_eq!(&activated.body[..], br#"{"length":22}"#);

    let key = forward(Method::GET, "/keys/default/key-file", Bytes::new())
        .await
        .expect("forwarded");
    assert_eq!(key.kind.expect("type"), "application/pgp-keys");
    forget().await;
}

#[tokio::test]
async fn refuses_machine_changes_where_the_installation_cannot_make_them() {
    let db = database::open_in_memory().await.expect("database");
    if Component::Cipher.installed().await.is_none() {
        assert!(toggle(true).await.is_err());
        assert!(remove().await.is_err());
        if !utils::is_real(Mode::Packages) {
            assert_eq!(
                install(&db).await.unwrap_err().0,
                StatusCode::SERVICE_UNAVAILABLE
            );
            assert!(update_installed().await.is_err());
        }
    }
}

#[tokio::test]
async fn follows_an_operation_as_a_task_of_the_application_that_started_it() {
    let engine = engine();
    let db = database::open_in_memory().await.expect("database");
    let request = json!({ "action": "seal", "paths": ["/srv/storage/a"], "lock": { "kind": "rule", "id": "daily" } });
    let id = "/srv/storage/a".len() as u64;
    engine.polls.store(0, Ordering::SeqCst);

    // The fake numbers the operation after the length of its first path.
    let started = start_job(&db, OWNER, request).await.expect("started");
    assert_eq!(started.status, StatusCode::ACCEPTED);
    assert_eq!(
        engine.last.lock().expect("lock")["lock"]["id"],
        "nas-backup-manager-daily"
    );
    let task = tasks::get(&db, &format!("cipher-{id}"))
        .await
        .expect("task");
    assert_eq!(
        (task.source.as_str(), task.name.as_str()),
        (OWNER, "Encrypt files")
    );
    assert!(task.cancellable);

    let finished = settled(&db, &format!("cipher-{id}")).await;
    assert_eq!(finished.state, TaskState::Failed);
    assert!(
        finished.detail.contains("target_exists"),
        "{}",
        finished.detail
    );

    assert_eq!(
        job("nas-file-manager", id).await.unwrap_err().0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(job(OWNER, 999).await.unwrap_err().0, StatusCode::NOT_FOUND);
    assert!(job(OWNER, id).await.expect("report").status.is_success());
    assert!(cancel_job(OWNER, id)
        .await
        .expect("cancelled")
        .status
        .is_success());
}

#[tokio::test]
async fn ends_a_finished_operation_as_done() {
    let engine = engine();
    let db = database::open_in_memory().await.expect("database");
    engine.polls.store(0, Ordering::SeqCst);
    owners().insert(7, OWNER.to_owned());
    tasks::register(
        &db,
        NewTask {
            id: "cipher-7".into(),
            source: OWNER.into(),
            name: "Encrypt files".into(),
            detail: String::new(),
            progress: None,
            pausable: false,
            cancellable: true,
        },
    )
    .await
    .expect("task");
    tokio::spawn(watch(db.clone(), 7));
    let finished = settled(&db, "cipher-7").await;
    assert_eq!(finished.state, TaskState::Done);
    assert_eq!(finished.progress, Some(100));
}

async fn watched(db: &SqlitePool, id: u64) -> tasks::Task {
    let task = format!("cipher-{id}");
    tasks::register(
        db,
        NewTask {
            id: task.clone(),
            source: OWNER.into(),
            name: "Encrypt files".into(),
            detail: String::new(),
            progress: None,
            pausable: false,
            cancellable: true,
        },
    )
    .await
    .expect("task");
    tokio::spawn(watch(db.clone(), id));
    settled(db, &task).await
}

#[tokio::test]
async fn a_report_missed_once_does_not_end_the_operation() {
    engine();
    let db = database::open_in_memory().await.expect("database");
    let finished = watched(&db, 9).await;
    assert_eq!(finished.state, TaskState::Failed);
    assert!(finished.detail.starts_with("1 of 2 files not processed"));

    let lost = watched(&db, 10).await;
    assert_eq!(lost.state, TaskState::Failed);
    assert_eq!(
        lost.detail,
        "the encryption engine no longer knows this operation"
    );
}

#[tokio::test]
async fn stops_the_operation_when_its_task_is_stopped() {
    let engine = engine();
    let db = database::open_in_memory().await.expect("database");
    tasks::register(
        &db,
        NewTask {
            id: "cipher-8".into(),
            source: OWNER.into(),
            name: "Encrypt files".into(),
            detail: String::new(),
            progress: None,
            pausable: false,
            cancellable: true,
        },
    )
    .await
    .expect("task");
    tokio::spawn(watch(db.clone(), 8));
    tasks::request(&db, "cipher-8", "stop")
        .await
        .expect("stop asked");
    for _ in 0..100 {
        if engine.cancelled.load(Ordering::SeqCst) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(engine.cancelled.load(Ordering::SeqCst));
    assert_eq!(
        tasks::get(&db, "cipher-8").await.expect("task").state,
        TaskState::Cancelled
    );
}
