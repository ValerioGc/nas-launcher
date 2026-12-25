use crate::support::{Checksum, Machine, Release, COMPONENTS};
use axum::http::StatusCode;
use nas_os_axum::{
    apps::services::nas_system_settings::{
        automatic_check::{self, AutomaticCheck},
        updates,
    },
    services::{database, mail_events, notifications::Notice, session::Session},
};
use sqlx::SqlitePool;
use std::{collections::BTreeMap, time::Duration};

#[tokio::test]
async fn sends_the_codes_of_the_account_through_the_email_application() {
    Machine::get();

    let status = mail_events::status().await;
    assert!(status.installed && status.sender);
    mail_events::send_code("owner@example.com", "verify", "123456")
        .await
        .expect("sent");
    let refused = mail_events::send_code("refused@example.com", "reset", "1").await;
    assert_eq!(refused.unwrap_err().0, StatusCode::BAD_REQUEST);
    let broken = mail_events::send_code("broken@example.com", "reset", "1").await;
    assert_eq!(broken.unwrap_err().0, StatusCode::BAD_GATEWAY);
}

/// One round of the automatic check, on a NAS with updates for the launcher, the system and an app.
async fn one_round(db: &SqlitePool) -> Vec<(String, BTreeMap<String, String>)> {
    let watching = tokio::spawn(automatic_check::watch(db.clone(), Session::default()));
    for _ in 0..500 {
        if updates::checks(db).await.automatic.is_some() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    watching.abort();
    assert!(updates::checks(db).await.automatic.is_some());
    let rows: Vec<(String, String)> =
        sqlx::query_as("SELECT key, params FROM notifications WHERE key LIKE '%Available'")
            .fetch_all(db)
            .await
            .expect("notifications");
    rows.into_iter()
        .map(|(key, params)| (key, serde_json::from_str(&params).expect("params")))
        .collect()
}

#[tokio::test]
async fn one_notification_tells_every_update_the_automatic_check_finds() {
    let machine = Machine::get();
    let _components = COMPONENTS.lock().await;
    machine.publish(
        "tests/nas-launcher",
        Release {
            version: "9.0.0",
            asset: "nas-os-9.0.0-linux-x64.tar.gz".to_owned(),
            files: vec![("install.sh", "#!/bin/sh\n".to_owned())],
            checksum: Checksum::Right,
        },
    );
    let db = database::open_in_memory().await.expect("database");
    mail_events::forward(&Notice::new("nasUpdated", "NAS updated", "Updated."));

    // With a mail application the check is on until the settings say otherwise.
    assert!(automatic_check::load(&db).await.expect("settings").on_start);
    let found = one_round(&db).await;
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].0, "updatesAvailable");
    let areas = &found[0].1["areas"];
    assert!(areas.starts_with("nas,systemSecurity"), "{areas}");
    assert_eq!(found[0].1["security"], "1");
    assert!(updates::checks(&db).await.components.is_some());
    assert!(updates::checks(&db).await.packages.is_some());
}

#[tokio::test]
async fn a_check_turned_off_only_sends_the_mails() {
    Machine::get();
    let _components = COMPONENTS.lock().await;
    let db = database::open_in_memory().await.expect("database");
    automatic_check::save(&db, AutomaticCheck::default())
        .await
        .expect("saved");

    let found = one_round(&db).await;
    assert!(found.is_empty(), "{found:?}");
}
