use super::*;

#[test]
fn a_finished_update_says_which_version_is_running() {
    let (notice, tone) = outcome("done", "0.2.0");

    assert_eq!(notice.key, "launcherUpdated");
    assert_eq!(notice.title, "Launcher updated");
    assert_eq!(
        notice.message,
        "The launcher was updated to the latest version (0.2.0)."
    );
    assert_eq!(notice.params["version"], "0.2.0");
    assert_eq!(tone, Tone::Success);
}

#[test]
fn an_update_of_more_components_names_them() {
    assert_eq!(outcome("done launcher", "0.2.0").0.key, "launcherUpdated");
    let (notice, tone) = outcome("done wizard gateway launcher", "0.2.0");
    assert_eq!(notice.key, "nasUpdated");
    assert_eq!(notice.params["components"], "wizard, gateway, launcher");
    assert_eq!(
        notice.message,
        "The NAS was updated (wizard, gateway, launcher). Running launcher version (0.2.0)."
    );
    assert_eq!(tone, Tone::Success);
}

#[test]
fn the_gateway_and_the_wizard_come_from_the_repositories_beside_the_launcher() {
    assert_eq!(
        sibling("ValerioGc/nas-launcher", "nas-gateway"),
        "ValerioGc/nas-gateway"
    );
    assert_eq!(sibling("", "nas-wizard"), "");
    assert_eq!(Component::Gateway.archive(), "gateway-update.tar");
    assert!(Component::Wizard < Component::Gateway && Component::Gateway < Component::Launcher);
}

#[test]
fn a_component_whose_version_is_unknown_takes_any_release() {
    assert!(is_update("0.1.15", None));
    assert!(is_update("0.1.15", Some("0.1.14")));
    assert!(!is_update("0.1.14", Some("0.1.14")));
    assert!(!is_update("0.1.13", Some("0.1.14")));
}

#[test]
fn a_newer_gateway_or_wizard_has_a_notice_of_its_own() {
    let notice = available_notice(Component::Gateway, "0.1.15", None);
    assert_eq!(notice.key, "componentUpdateAvailable");
    assert_eq!(notice.params["component"], "gateway");
    assert_eq!(notice.params["current"], "-");
    let notice = available_notice(Component::Launcher, "0.2.0", Some("0.1.0"));
    assert_eq!(notice.key, "launcherUpdateAvailable");
}

#[test]
fn the_newer_components_make_one_notification_whatever_their_number() {
    let found = BTreeMap::from([
        (
            Component::Launcher,
            ("0.9.11".to_owned(), Some("0.9.9".to_owned())),
        ),
        (Component::Gateway, ("0.9.5".to_owned(), None)),
        (
            Component::Wizard,
            ("0.9.6".to_owned(), Some("0.9.4".to_owned())),
        ),
    ]);
    let notice = updates_notice(&found);
    assert_eq!(notice.key, "nasUpdatesAvailable");
    assert_eq!(notice.params["count"], "3");
    assert_eq!(
        notice.params["components"],
        "wizard 0.9.6, gateway 0.9.5, launcher 0.9.11"
    );
}

#[test]
fn the_encryption_engine_has_a_notice_and_a_version_of_its_own() {
    let notice = available_notice(Component::Cipher, "0.2.0", None);
    assert_eq!(notice.key, "cipherUpdateAvailable");
    assert_eq!(notice.params["current"], "-");
    assert_eq!(Component::Cipher.archive(), "cipher-update.tar");
    assert_eq!(version_in("nas-cipher 0.1.0\n").as_deref(), Some("0.1.0"));
    assert_eq!(version_in("0.1.0").as_deref(), Some("0.1.0"));
    assert_eq!(version_in("  "), None);
    assert_eq!(version_in(&"9".repeat(65)), None);
}

#[tokio::test]
async fn the_version_installed_is_read_from_the_binary_of_each_component() {
    assert_eq!(
        Component::Launcher.installed().await,
        Some(Some(env!("CARGO_PKG_VERSION").to_owned()))
    );
    std::env::set_var("NAS_WIZARD_BINARY", "/no/such/wizard");
    assert_eq!(Component::Wizard.installed().await, None);
    std::env::set_var("NAS_GATEWAY_BINARY", "/bin/false");
    assert_eq!(Component::Gateway.installed().await, Some(None));
}

#[test]
fn a_failed_update_names_its_cause_and_stage_without_the_technical_reason() {
    let (notice, tone) = outcome(
        "rolled-back after the restart the launcher does not answer",
        "0.1.6",
    );
    assert_eq!(notice.key, "launcherRolledBack");
    assert_eq!(
        notice.message,
        "Update failed after the restart, the launcher does not answer. The previous version was restored (0.1.6)."
    );
    assert_eq!(notice.params["stage"], "updateAfterRestart");
    assert_eq!(notice.params["cause"], "updateLauncher");
    assert_eq!(tone, Tone::Error);

    let (notice, tone) = outcome(
        "rollback-failed the NAS no longer reaches api.github.com, and the previous version does not work either (the NAS no longer reaches api.github.com)",
        "0.1.6",
    );
    assert_eq!(notice.key, "launcherRollbackFailed");
    assert_eq!(notice.params["stage"], "updateDuringInstall");
    assert_eq!(notice.params["cause"], "updateInternet");
    assert!(notice.message.contains("not fully restored"));
    assert!(!notice.message.contains("api.github.com"));
    assert_eq!(tone, Tone::Error);

    let (notice, _) = outcome(
        "failed the release of the launcher has no installer",
        "0.1.6",
    );
    assert_eq!(notice.key, "launcherUpdateFailed");
    assert_eq!(
        notice.message,
        "Update not started, the downloaded package is not valid. No changes applied."
    );
    assert_eq!(notice.params["cause"], "updateRelease");
}

#[test]
fn every_reason_of_the_helper_has_its_cause() {
    for (reason, expected) in [
        ("the installer of the gateway failed", "updateInstaller"),
        ("the new gateway does not answer", "updateGateway"),
        (
            "the gateway does not answer on the HTTPS port 443",
            "updateGateway",
        ),
        (
            "the interface eth0 lost its address, the default route is gone",
            "updateNetwork",
        ),
        ("the default route is gone", "updateNetwork"),
        ("the base firewall is not loaded", "updateFirewall"),
        (
            "the update was cut short before it ended",
            "updateInterrupted",
        ),
        (
            "the update was stopped before it began",
            "updateInterrupted",
        ),
        (
            "not enough free space in /var/lib/nas-os/backups for the backup",
            "updateSpace",
        ),
        ("the backup could not be written", "updateBackup"),
        ("nothing of the NAS to back up", "updateBackup"),
        ("no release in /var/lib/nas-os", "updateRelease"),
        (
            "the release of the wizard is not a readable archive",
            "updateRelease",
        ),
        (
            "the previous update has not been checked yet",
            "updatePending",
        ),
        ("nas-os did not stop", "updateServices"),
        ("the state of the update cannot be read", "updateOther"),
    ] {
        assert_eq!(cause(reason), expected, "{reason}");
    }
}

#[test]
fn the_journal_of_the_check_after_the_restart_explains_a_rollback_it_made() {
    assert_eq!(
        journal_of("rolled-back after the restart the launcher does not answer"),
        "nas-os-update-verify.service"
    );
    assert_eq!(
        journal_of("rolled-back the update was cut short before it ended"),
        "nas-os-update-verify.service"
    );
    assert_eq!(
        journal_of("rolled-back the installer of the launcher failed"),
        "nas-os-update.service"
    );
}

#[test]
fn an_interrupted_update_says_where_it_stopped() {
    let (notice, tone) = outcome("installing", "0.1.6");

    assert_eq!(notice.key, "launcherUpdateInterrupted");
    assert_eq!(notice.params["step"], "installing");
    assert!(notice.message.contains("during the installing step"));
    assert_eq!(tone, Tone::Warning);
}

#[test]
fn an_update_is_in_progress_while_one_of_its_units_works() {
    assert!(in_progress("activating\n\ninactive\n"));
    assert!(in_progress("inactive\n\nactive\n"));
    assert!(!in_progress("inactive\n\nfailed\n"));
    assert!(!in_progress(""));
}

async fn recorded(db: &SqlitePool) -> Vec<String> {
    sqlx::query_scalar("SELECT key FROM notifications ORDER BY id")
        .fetch_all(db)
        .await
        .expect("notifications")
}

fn status_file(name: &str, status: &str) -> std::path::PathBuf {
    let path = std::env::temp_dir().join(format!("nas-os-{name}-{}.status", std::process::id()));
    std::fs::write(&path, status).expect("status");
    path
}

#[tokio::test]
async fn a_launcher_started_by_its_own_update_waits_for_the_end_instead_of_a_warning() {
    let db = crate::services::database::open_in_memory()
        .await
        .expect("db");
    let path = status_file("settle", "installing\n");
    let checks = std::sync::atomic::AtomicU32::new(0);
    let writer = path.clone();

    settle(&db, &path, Duration::from_millis(1), 50, || {
        if checks.fetch_add(1, std::sync::atomic::Ordering::SeqCst) == 2 {
            std::fs::write(&writer, "done\n").expect("status");
        }
        async { true }
    })
    .await;

    assert_eq!(recorded(&db).await, ["launcherUpdated"]);
    assert!(!path.exists());
}

#[tokio::test]
async fn a_step_left_with_no_update_running_is_a_real_interruption() {
    let db = crate::services::database::open_in_memory()
        .await
        .expect("db");
    let path = status_file("interrupted", "installing\n");

    settle(&db, &path, Duration::from_millis(1), 50, || async { false }).await;

    assert_eq!(recorded(&db).await, ["launcherUpdateInterrupted"]);
    settle(&db, &path, Duration::from_millis(1), 50, || async { false }).await;
    assert_eq!(recorded(&db).await.len(), 1);
}

#[tokio::test]
async fn each_check_keeps_its_own_time_and_leaves_the_other_one() {
    let db = crate::services::database::open_in_memory()
        .await
        .expect("database");
    assert_eq!(checks(&db).await, Checks::default());

    record_check(&db, |checks| &mut checks.packages).await;
    let first = checks(&db).await;
    assert!(first.packages.is_some());
    assert_eq!(first.components, None);

    record_check(&db, |checks| &mut checks.components).await;
    let both = checks(&db).await;
    assert_eq!(both.packages, first.packages);
    assert!(both.components.is_some());
}
