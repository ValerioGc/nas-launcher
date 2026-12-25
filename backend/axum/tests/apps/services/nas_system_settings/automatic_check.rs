use super::*;
use crate::{apps::services::nas_system_settings::updates::Component, services::database};
use std::collections::BTreeMap;

const HOUR: i64 = 60 * 60 * 1000;
const NOW: i64 = 1_000 * HOUR;

fn package(id: &str, version: &str, level: Level) -> Package {
    Package {
        id: id.to_owned(),
        current: "1".to_owned(),
        version: version.to_owned(),
        level,
    }
}

fn offer(id: &str, update_available: bool) -> Offer {
    Offer {
        system: false,
        id: id.to_owned(),
        name: id.to_owned(),
        info: String::new(),
        repository: format!("example/{id}"),
        logo: String::new(),
        installed_version: Some("1.0.0".to_owned()),
        latest_version: Some("1.1.0".to_owned()),
        update_available,
    }
}

fn launcher(version: &str) -> NewReleases {
    BTreeMap::from([(Component::Launcher, (version.to_owned(), None))])
}

#[test]
fn a_check_at_the_start_runs_once_and_a_periodic_one_when_its_time_has_passed() {
    let off = AutomaticCheck::default();
    assert!(!off.due(true, None, NOW));

    let at_start = AutomaticCheck {
        on_start: true,
        ..off
    };
    assert!(at_start.due(true, Some(NOW), NOW));
    assert!(!at_start.due(false, None, NOW));

    let daily = AutomaticCheck {
        periodic: true,
        ..off
    };
    assert!(daily.due(false, None, NOW));
    assert!(!daily.due(true, Some(NOW - 23 * HOUR), NOW));
    assert!(daily.due(false, Some(NOW - 24 * HOUR), NOW));
    // The clock was ahead at the last check.
    assert!(daily.due(false, Some(NOW + HOUR), NOW));
}

#[test]
fn one_notification_counts_the_updates_and_says_where_they_are() {
    let found = Found {
        nas: Some(launcher("2.0.0")),
        system: Some(vec![
            package("bash", "2", Level::Stable),
            package("openssl", "3", Level::Security),
        ]),
        apps: Some(vec![offer("photos", true), offer("music", false)]),
    };
    let told = notice(&found).expect("a notice");
    assert_eq!(told.key, "updatesAvailable");
    assert_eq!(told.params["count"], "4");
    assert_eq!(told.params["security"], "1");
    assert_eq!(told.params["areas"], "nas,systemSecurity,apps");

    let ordinary = Found {
        system: Some(vec![package("bash", "2", Level::Stable)]),
        ..Found::default()
    };
    assert_eq!(
        notice(&ordinary).expect("a notice").params["areas"],
        "system"
    );
}

#[test]
fn nothing_to_install_makes_no_notification() {
    assert!(notice(&Found::default()).is_none());
    let current = Found {
        nas: Some(NewReleases::new()),
        system: Some(Vec::new()),
        apps: Some(vec![offer("music", false)]),
    };
    assert!(notice(&current).is_none());
}

#[test]
fn a_version_is_told_once_even_when_a_source_does_not_answer_in_between() {
    let mut seen = Seen::default();
    let bash = [package("bash", "2", Level::Stable)];
    assert!(!seen.take_untold());

    assert!(seen.take_nas(Some(&launcher("2.0.0"))));
    assert!(seen.take_system(Some(&bash)));
    assert!(seen.take_untold());

    assert!(!seen.take_nas(None));
    assert!(!seen.take_system(Some(&bash)));
    assert!(!seen.take_untold());
    assert!(!seen.take_nas(Some(&launcher("2.0.0"))));
    assert!(!seen.take_untold());

    assert!(seen.take_apps(Some(&[offer("photos", true)])));
    assert!(seen.take_untold());
    assert!(seen.take_nas(Some(&launcher("2.1.0"))));
    assert!(seen.take_untold());
}

#[tokio::test]
async fn the_check_is_off_until_it_is_chosen_and_keeps_what_is_saved() {
    let db = database::open_in_memory().await.expect("database");
    assert_eq!(
        load(&db).await.expect("defaults"),
        AutomaticCheck::default()
    );

    let wanted = AutomaticCheck {
        on_start: true,
        periodic: true,
        frequency: Frequency::Weekly,
    };
    save(&db, wanted).await.expect("saved");
    assert_eq!(load(&db).await.expect("read"), wanted);
}
