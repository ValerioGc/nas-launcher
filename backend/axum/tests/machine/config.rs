use crate::support::{Checksum, Machine, Release};
use axum::{routing::get, Json, Router};
use nas_os_axum::{
    apps::services::nas_system_settings::config,
    services::{
        app_settings::{self, AppSettings},
        database, packages,
    },
};
use serde_json::{json, Value};
use std::{
    sync::{Arc, Mutex},
    time::Duration,
};

type Taken = Arc<Mutex<Vec<Value>>>;

fn manifest(id: &str) -> String {
    json!({
        "manifest_version": 1,
        "app": { "id": id, "name": id, "version": "1.0.0" },
        "run": { "exec": "bin/run" },
        "provides": [{ "capability": "config", "version": 1, "endpoint": "/internal/config" }],
    })
    .to_string()
}

/// Answers on the socket of an application that gives its settings, and keeps those it takes.
fn listen(machine: &Machine, id: &str) -> Taken {
    let taken = Taken::default();
    let kept = Arc::clone(&taken);
    let router = Router::new().route(
        "/internal/config",
        get(|| async { Json(json!({ "rules": ["one"] })) }).post(
            move |Json(settings): Json<Value>| async move {
                kept.lock().expect("lock").push(settings);
                Json(json!({}))
            },
        ),
    );
    let socket = machine.root.join(format!("sockets/{id}.sock"));
    let listener = tokio::net::UnixListener::bind(socket).expect("socket");
    tokio::spawn(async move { axum::serve(listener, router).await.expect("application") });
    taken
}

#[tokio::test]
async fn the_settings_an_application_keeps_travel_only_when_chosen() {
    let machine = Machine::get();
    let db = database::open_in_memory().await.expect("database");
    let folder = machine.root.join("apps/settled");
    std::fs::create_dir_all(&folder).expect("application");
    std::fs::write(folder.join("nas-app.json"), manifest("settled")).expect("manifest");
    let taken = listen(machine, "settled");

    assert!(config::exportable().await.contains(&"settled".to_owned()));
    let without = config::export(&db, &[]).await.expect("export");
    assert!(without.app_settings.is_empty());
    let with = config::export(&db, &["settled".to_owned()])
        .await
        .expect("export");
    assert_eq!(with.app_settings["settled"], json!({ "rules": ["one"] }));
    assert!(config::export(&db, &["mailer".to_owned()]).await.is_err());

    config::import(&db, without).await.expect("import");
    assert!(taken.lock().expect("lock").is_empty());
    config::import(&db, with).await.expect("import");
    assert_eq!(*taken.lock().expect("lock"), [json!({ "rules": ["one"] })]);
}

#[tokio::test]
async fn an_application_takes_its_settings_at_the_end_of_its_installation() {
    let machine = Machine::get();
    let db = database::open_in_memory().await.expect("database");
    machine.publish(
        "tests/keeper",
        Release {
            version: "1.0.0",
            asset: "keeper-1.0.0.tar.gz".to_owned(),
            files: vec![
                ("nas-app.json", manifest("keeper")),
                ("bin/run", "#!/bin/sh\n".to_owned()),
            ],
            checksum: Checksum::Right,
        },
    );
    let taken = listen(machine, "keeper");
    let settings = AppSettings::from([("keeper".to_owned(), json!({ "rules": ["two"] }))]);
    app_settings::wait(&db, &settings).await.expect("kept");
    packages::start_install(&db, "keeper")
        .await
        .expect("started");
    for _ in 0..250 {
        if !taken.lock().expect("lock").is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(*taken.lock().expect("lock"), [json!({ "rules": ["two"] })]);
}
