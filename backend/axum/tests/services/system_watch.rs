use super::*;

fn failed(unit: &str) -> Problem {
    Problem::ServiceFailed {
        unit: unit.to_owned(),
    }
}

fn space(percent: u8) -> Problem {
    Problem::Space {
        id: "/".to_owned(),
        name: "/".to_owned(),
        percent,
    }
}

fn round(problems: &[Problem]) -> Round {
    Round {
        problems: problems.to_vec(),
        unread: Vec::new(),
    }
}

/// The events of the same round seen `times` in a row.
fn rounds(watch: &mut Watch, problems: &[Problem], times: u32) -> Vec<Event> {
    (0..times)
        .flat_map(|_| watch.observe(round(problems)))
        .collect()
}

#[test]
fn a_failure_that_lasts_is_notified_once_and_again_when_it_is_over() {
    let mut watch = Watch::default();
    let smbd = failed("smbd.service");
    assert!(rounds(&mut watch, std::slice::from_ref(&smbd), 2).is_empty());
    assert_eq!(
        rounds(&mut watch, std::slice::from_ref(&smbd), 5),
        [Event::Found(smbd.clone())]
    );
    assert!(rounds(&mut watch, &[], 2).is_empty());
    assert_eq!(rounds(&mut watch, &[], 3), [Event::Over(smbd)]);
}

#[test]
fn a_short_failure_makes_no_notice() {
    let mut watch = Watch::default();
    let app = failed("nas-app@one.service");
    assert!(rounds(&mut watch, std::slice::from_ref(&app), 2).is_empty());
    assert!(rounds(&mut watch, &[], 5).is_empty());
    assert!(
        rounds(&mut watch, &[app], 2).is_empty(),
        "counted from one again"
    );
    let index = failed("nas-os-apt@refresh.service");
    assert!(
        rounds(&mut watch, &[index], 14).is_empty(),
        "it is tried again meanwhile"
    );
}

#[test]
fn a_check_without_an_answer_does_not_end_a_problem() {
    let mut watch = Watch::default();
    let smbd = failed("smbd.service");
    rounds(&mut watch, std::slice::from_ref(&smbd), 3);
    for _ in 0..5 {
        let events = watch.observe(Round {
            problems: Vec::new(),
            unread: vec![Check::Failed],
        });
        assert!(events.is_empty());
    }
    assert!(rounds(&mut watch, &[smbd], 3).is_empty());
}

#[test]
fn a_worse_level_is_notified_again_and_a_better_one_is_not() {
    let mut watch = Watch::default();
    assert_eq!(rounds(&mut watch, &[space(91)], 3).len(), 1);
    assert_eq!(
        rounds(&mut watch, &[space(96)], 2),
        [Event::Found(space(96))]
    );
    assert!(rounds(&mut watch, &[space(92)], 3).is_empty());
    assert!(rounds(&mut watch, &[space(97)], 3).is_empty());
}

#[test]
fn a_notified_filesystem_has_to_go_well_below_the_threshold() {
    let usage = |percent: u8| {
        vec![storage::Usage {
            id: "/".to_owned(),
            name: "/".to_owned(),
            percent,
        }]
    };
    let mut watch = Watch::default();
    assert!(watch.full(usage(89)).is_empty());
    assert_eq!(watch.full(usage(90)), [space(90)]);
    rounds(&mut watch, &[space(90)], 3);
    assert_eq!(watch.full(usage(88)), [space(88)]);
    assert!(watch.full(usage(87)).is_empty());
}

#[tokio::test]
async fn a_restart_of_the_launcher_remembers_what_was_notified() {
    let folder = std::env::temp_dir().join(format!("nas-system-watch-{}", std::process::id()));
    std::fs::create_dir_all(&folder).expect("folder");
    let path = folder.join(STATE);
    assert_eq!(restored(&path).await, Watch::default());

    let mut watch = Watch::default();
    let (known, fresh) = (failed("smbd.service"), failed("nmbd.service"));
    rounds(&mut watch, std::slice::from_ref(&known), 3);
    rounds(&mut watch, &[known.clone(), fresh.clone()], 1);
    watch.disks.insert(
        "wwn/1/2".to_owned(),
        Reading {
            next: 5,
            problem: None,
        },
    );
    keep(&path, &watch.kept()).await.expect("kept");

    let mut again = restored(&path).await;
    assert_eq!(again, watch.kept());
    assert_eq!(
        rounds(&mut again, &[known, fresh.clone()], 3),
        [Event::Found(fresh)],
        "only the one not notified yet"
    );
    std::fs::write(&path, "cut").expect("broken file");
    assert_eq!(restored(&path).await, Watch::default());
    std::fs::remove_dir_all(&folder).expect("removed");
}

fn health(health: Health) -> Problem {
    Problem::DiskHealth {
        identity: "wwn/1/2".to_owned(),
        name: "WD Red".to_owned(),
        health,
        reasons: vec!["Reallocated_Sector_Ct: 12".to_owned()],
    }
}

#[test]
fn every_problem_has_its_notice() {
    let unmounted = Problem::Unmounted {
        uuid: "ab-12".to_owned(),
        name: "Photos".to_owned(),
        reason: "bad superblock".to_owned(),
    };
    let restarting = Problem::ServiceRestarting {
        unit: "nas-app@one.service".to_owned(),
    };
    let outdated = Problem::Definitions { updated_at: 42 };
    let restart = Problem::Restart {
        kernel: "6.12.122+deb13-amd64".to_owned(),
    };
    let expected = [
        (
            failed("smbd.service"),
            "system",
            Tone::Error,
            "serviceFailed",
            Some("serviceRestored"),
        ),
        (
            restarting,
            "nas-app-manager",
            Tone::Error,
            "serviceRestarting",
            Some("serviceRestored"),
        ),
        (
            outdated,
            "nas-security-center",
            Tone::Warning,
            "antivirusOutdated",
            Some("antivirusUpdated"),
        ),
        (
            space(90),
            "nas-disk-manager",
            Tone::Warning,
            "diskSpaceLow",
            Some("diskSpaceFreed"),
        ),
        (
            space(95),
            "nas-disk-manager",
            Tone::Error,
            "diskSpaceCritical",
            Some("diskSpaceFreed"),
        ),
        (
            unmounted,
            "nas-disk-manager",
            Tone::Error,
            "diskNotMounted",
            Some("diskMounted"),
        ),
        (
            health(Health::Damaged),
            "nas-disk-manager",
            Tone::Warning,
            "diskDamaged",
            None,
        ),
        (
            health(Health::Failing),
            "nas-disk-manager",
            Tone::Error,
            "diskFailing",
            None,
        ),
        (restart, "system", Tone::Info, "restartRequired", None),
    ];
    for (problem, source, tone, key, over) in expected {
        let (from, level, notice) = found_notice(&problem);
        assert_eq!((from, level, notice.key), (source, tone, key));
        assert_eq!(over_notice(&problem).map(|(_, notice)| notice.key), over);
    }
}

#[test]
fn the_notices_carry_what_the_interface_fills_in() {
    let (_, _, notice) = found_notice(&failed("nas-app@one.service"));
    assert_eq!(notice.params["unit"], "one");
    let (_, _, notice) = found_notice(&space(93));
    assert_eq!(notice.params["disk"], "systemDisk");
    assert_eq!(notice.params["percent"], "93");
    let (_, notice) = over_notice(&space(93)).expect("notice");
    assert_eq!(notice.params.len(), 1, "the old percentage is left out");
    let (_, _, notice) = found_notice(&Problem::Definitions { updated_at: 42 });
    assert_eq!(notice.params["updatedAt"], "42");
}
