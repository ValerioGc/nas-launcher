use super::*;
use crate::services::database;
use serde_json::json;

#[test]
fn takes_only_an_object_for_each_application_within_the_size() {
    let of = |id: &str, value: Value| AppSettings::from([(id.to_owned(), value)]);
    assert!(validate(&of("nas-backup-manager", json!({ "rules": [] }))).is_ok());
    assert!(validate(&of("../etc", json!({}))).is_err());
    assert!(validate(&of("nas-backup-manager", json!([]))).is_err());
    assert!(validate(&of(
        "nas-backup-manager",
        json!({ "a": "x".repeat(MAX_BYTES) })
    ))
    .is_err());
}

#[tokio::test]
async fn settings_without_their_application_leave_a_notification() {
    let db = database::open_in_memory().await.expect("database");
    let settings = AppSettings::from([("nas-not-installed".to_owned(), json!({}))]);
    deliver(&db, settings).await;
    let told: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM notifications WHERE key = 'configAppSettingsFailed'",
    )
    .fetch_one(&db)
    .await
    .expect("notifications");
    assert_eq!(told, 1);
}

#[tokio::test]
async fn settings_wait_for_their_application_and_are_given_once() {
    let db = database::open_in_memory().await.expect("database");
    let waiting = AppSettings::from([
        ("nas-first".to_owned(), json!({ "a": 1 })),
        ("nas-second".to_owned(), json!({ "b": 2 })),
    ]);
    wait(&db, &waiting).await.expect("kept");
    installed(&db, "nas-other").await;
    installed(&db, "nas-first").await;
    let left: AppSettings = settings::read(&db, Section::WaitingAppSettings)
        .await
        .expect("left");
    assert_eq!(left.keys().collect::<Vec<_>>(), ["nas-second"]);
}
