use super::*;

const PASSWORD: Setting = Setting {
    enabled: true,
    keys_only: false,
};

fn report(port: &str, server: &str) -> Report {
    Report {
        port: port.into(),
        server: server.into(),
        ..Report::default()
    }
}

#[test]
fn the_setting_is_read_back_and_anything_else_means_closed() {
    for text in ["on password", "on keys", "off password", "off keys"] {
        assert_eq!(Setting::parse(text).expect(text).document(), text);
    }
    for text in ["", "on", "on  keys", "on keys\n", "yes password", "on both"] {
        assert_eq!(Setting::parse(text), None, "{text:?}");
    }
    assert!(!Setting::default().enabled);
}

#[test]
fn the_report_of_the_helper_is_read_and_its_empty_values_are_left_out() {
    let read =
        Report::parse("port=open\nserver=active\nadmin=valerio\nkeys=2\nfailure=\nother=1\n");
    assert_eq!(read.admin.as_deref(), Some("valerio"));
    assert_eq!((read.port.as_str(), read.keys), ("open", 2));
    assert_eq!(read.failure, None);

    let failed = Report::parse("admin=\nkeys=x\nfailure=install\n");
    assert_eq!((failed.admin, failed.keys), (None, 0));
    assert_eq!(failed.failure.as_deref(), Some("install"));
}

#[test]
fn a_port_or_a_server_that_does_not_follow_the_setting_is_a_problem() {
    let off = Setting::default();
    assert_eq!(problem(PASSWORD, &report("open", "active")), None);
    assert_eq!(
        problem(PASSWORD, &report("closed", "active")),
        Some(SshProblem::NotOpened)
    );
    assert_eq!(
        problem(PASSWORD, &report("open", "stopped")),
        Some(SshProblem::ServerStopped)
    );
    assert_eq!(problem(off, &report("closed", "active")), None);
    assert_eq!(problem(off, &report("open", "missing")), None);
    assert_eq!(
        problem(off, &report("open", "active")),
        Some(SshProblem::NotClosed)
    );
    assert_eq!(
        problem(off, &report("unknown", "active")),
        Some(SshProblem::NotClosed)
    );
}

#[test]
fn a_change_in_progress_is_not_reported_as_a_problem() {
    let status = describe(true, true, PASSWORD, report("closed", "missing"));
    assert!(status.busy && status.enabled && !status.installed);
    assert_eq!(status.problem, None);
}

#[tokio::test]
async fn a_refused_activation_goes_back_and_a_refused_closing_stays_requested() {
    let directory = std::env::temp_dir().join(format!("nas-ssh-{}", std::process::id()));
    tokio::fs::create_dir_all(&directory).await.expect("folder");
    let file = directory.join("ssh");
    let refused = || async { Err(ApiFailure::unavailable("ssh_install")) };

    assert_eq!(saved(Some(file.clone())).await, Setting::default());
    assert!(apply_setting(Some(file.clone()), PASSWORD, refused())
        .await
        .is_err());
    assert!(!saved(Some(file.clone())).await.enabled);

    apply_setting(Some(file.clone()), PASSWORD, async { Ok(()) })
        .await
        .expect("on");
    assert_eq!(saved(Some(file.clone())).await, PASSWORD);

    assert!(
        apply_setting(Some(file.clone()), Setting::default(), refused())
            .await
            .is_err()
    );
    assert!(!saved(Some(file.clone())).await.enabled);

    tokio::fs::write(&file, "damaged").await.expect("damaged");
    assert_eq!(saved(Some(file)).await, Setting::default());
    assert_eq!(saved(None).await, Setting::default());
    let missing = directory.join("missing").join("ssh");
    assert!(apply_setting(Some(missing), PASSWORD, async { Ok(()) })
        .await
        .is_err());
    assert!(apply_setting(None, PASSWORD, async { Ok(()) })
        .await
        .is_err());
    tokio::fs::remove_dir_all(&directory).await.expect("clean");
}

#[tokio::test]
async fn ssh_is_not_managed_outside_a_nas() {
    let db = database::open_in_memory().await.expect("database");
    let current = status().await.expect("status");
    assert!(!current.available && !current.enabled);
    assert_eq!(current.problem, None);
    assert!(enable(&db, SshAccess { keys_only: false }).await.is_err());
    assert!(disable(&db).await.is_err());
    close_after_setup(&db).await;
    report_saved(db.clone()).await;
    let written: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM notifications")
        .fetch_one(&db)
        .await
        .expect("count");
    assert_eq!(written, 0);
}

#[test]
fn the_notices_name_the_user_and_never_the_way_in() {
    assert_eq!(opened("valerio").params["user"], "valerio");
    for notice in [opened("valerio"), closed(), kept(), not_closed()] {
        assert!(!notice.message.contains("password"), "{}", notice.message);
    }
}
