use super::*;
use crate::{apps::services::nas_system_settings::updates::Component, services::database};
use std::collections::BTreeMap;

fn package(id: &str, version: &str, level: Level) -> Package {
    Package {
        id: id.to_owned(),
        current: "1".to_owned(),
        version: version.to_owned(),
        level,
    }
}

fn launcher(version: &str) -> NewReleases {
    BTreeMap::from([(Component::Launcher, (version.to_owned(), None))])
}

#[test]
fn one_notification_counts_the_updates_and_says_where_they_are() {
    let found = Found {
        nas: Some(launcher("2.0.0")),
        system: Some(vec![
            package("bash", "2", Level::Stable),
            package("openssl", "3", Level::Security),
        ]),
    };
    let told = notice(&found).expect("a notice");
    assert_eq!(told.key, "updatesAvailable");
    assert_eq!(told.params["count"], "3");
    assert_eq!(told.params["security"], "1");
    assert_eq!(told.params["areas"], "nas,systemSecurity");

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
    };
    assert!(notice(&current).is_none());
}

#[test]
fn a_version_is_told_once_even_when_a_source_does_not_answer_in_between() {
    let mut seen = Seen::default();
    let bash = [package("bash", "2", Level::Stable)];
    assert!(seen.take_nas(Some(&launcher("2.0.0"))));
    assert!(seen.take_system(Some(&bash)));

    assert!(!seen.take_nas(None));
    assert!(!seen.take_system(Some(&bash)));
    assert!(!seen.take_nas(Some(&launcher("2.0.0"))));
    assert!(seen.take_nas(Some(&launcher("2.1.0"))));
}

#[tokio::test]
async fn the_check_is_off_until_it_is_chosen_and_keeps_what_is_saved() {
    let db = database::open_in_memory().await.expect("database");
    assert_eq!(
        load(&db).await.expect("defaults"),
        AutomaticCheck::default()
    );

    let wanted = AutomaticCheck { on_start: true };
    save(&db, wanted).await.expect("saved");
    assert_eq!(load(&db).await.expect("read"), wanted);
}

#[test]
fn the_periodic_check_of_an_earlier_version_is_left_out() {
    let saved = r#"{"onStart":true,"periodic":true,"frequency":"weekly"}"#;
    let read: AutomaticCheck = serde_json::from_str(saved).expect("settings");
    assert_eq!(read, AutomaticCheck { on_start: true });
}
