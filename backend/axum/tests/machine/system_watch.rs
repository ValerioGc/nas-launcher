use crate::support::{Machine, ROOT_OPERATIONS};
use nas_os_axum::services::{
    database,
    system_watch::{self, Check, Problem, Watch},
};

async fn keys(db: &sqlx::SqlitePool) -> Vec<(String, String)> {
    sqlx::query_as("SELECT key, source FROM notifications ORDER BY key")
        .fetch_all(db)
        .await
        .expect("notifications")
}

#[tokio::test]
async fn notifies_a_failed_service_and_a_volume_that_did_not_mount() {
    let _operations = ROOT_OPERATIONS.lock().await;
    let machine = Machine::get();
    let db = database::open_in_memory().await.expect("database");
    let failed = machine.root.join("answers/systemctl@list-units");
    let unmounted = machine.root.join("state/storage-unmounted.tsv");
    std::fs::write(&failed, r#"[{"unit":"smbd.service"}]"#).expect("failed units");
    std::fs::write(&unmounted, "old-v\tbad superblock\n").expect("unmounted volumes");

    let mut watch = Watch::default();
    let round = watch.look(&db).await;
    assert!(!round.unread.contains(&Check::Failed));
    assert!(round.problems.contains(&Problem::ServiceFailed {
        unit: "smbd.service".to_owned()
    }));
    assert!(round.problems.iter().any(
        |problem| matches!(problem, Problem::Unmounted { reason, .. } if reason == "bad superblock")
    ));
    assert!(!machine
        .calls("systemctl start nas-os-storage-smart.service")
        .is_empty());

    for _ in 0..4 {
        system_watch::check(&db, &mut watch).await;
    }
    let found = keys(&db).await;
    for expected in [
        ("serviceFailed", "system"),
        ("diskNotMounted", "nas-disk-manager"),
    ] {
        let count = found
            .iter()
            .filter(|(key, source)| (key.as_str(), source.as_str()) == expected)
            .count();
        assert_eq!(count, 1, "{expected:?}");
    }

    // The service works again, while the volume was unplugged and is not announced as mounted.
    std::fs::write(&failed, "[]").expect("no failed unit");
    std::fs::write(&unmounted, "").expect("no volume");
    machine.activate("smbd.service", true);
    for _ in 0..4 {
        system_watch::check(&db, &mut watch).await;
    }
    let found = keys(&db).await;
    assert!(found.iter().any(|(key, _)| key == "serviceRestored"));
    assert!(!found.iter().any(|(key, _)| key == "diskMounted"));
    machine.activate("smbd.service", false);
    let _ = std::fs::remove_file(&failed);
    let _ = std::fs::remove_file(&unmounted);
}
