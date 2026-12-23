use super::*;

fn folder(name: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!("nas-cgroups-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&path);
    fs::create_dir_all(&path).expect("folder");
    path
}

fn unit(path: &Path, current: u64, file: u64, usage: u64, kills: u64) {
    fs::create_dir_all(path).expect("unit");
    fs::write(path.join("memory.current"), format!("{current}\n")).expect("current");
    fs::write(
        path.join("memory.stat"),
        format!("anon 10\nfile {file}\nkernel 3\n"),
    )
    .expect("stat");
    fs::write(
        path.join("cpu.stat"),
        format!("usage_usec {usage}\nuser_usec 1\n"),
    )
    .expect("cpu");
    fs::write(
        path.join("memory.events"),
        format!("low 0\noom 0\noom_kill {kills}\n"),
    )
    .expect("events");
}

#[test]
fn finds_the_units_of_the_nas_by_name_and_by_slice() {
    let root = folder("tracked");
    let system = root.join("system.slice");
    unit(&system.join("nas-os.service"), 1, 0, 0, 0);
    unit(&system.join("smbd.service"), 1, 0, 0, 0);
    unit(&system.join("cron.service"), 1, 0, 0, 0);
    unit(
        &system.join("system-nas\\x2dapp.slice/nas-app@nas-file-manager.service"),
        1,
        0,
        0,
        0,
    );
    unit(
        &system.join("system-nas\\x2dapp.slice/nas-app@machine.service"),
        1,
        0,
        0,
        0,
    );
    unit(
        &system.join("system-nas\\x2dapp.slice/nas-app@launcher.service"),
        1,
        0,
        0,
        0,
    );
    unit(
        &system.join("system-syncthing.slice/syncthing@nas.service"),
        1,
        0,
        0,
        0,
    );

    let found: Vec<(String, Kind)> = tracked(&root)
        .into_iter()
        .map(|unit| (unit.id, unit.kind))
        .collect();
    assert_eq!(
        found,
        [
            ("launcher".to_owned(), Kind::Launcher),
            ("nas-file-manager".to_owned(), Kind::App),
            ("smbd".to_owned(), Kind::System),
            ("syncthing@nas".to_owned(), Kind::System),
        ]
    );
    assert!(tracked(&root.join("missing")).is_empty());
    let _ = fs::remove_dir_all(root);
}

#[test]
fn reads_memory_without_the_cache_and_the_processor_time() {
    let root = folder("read");
    unit(&root, 5000, 1200, 777, 2);
    assert_eq!(
        read(&root),
        Some(Reading {
            memory: 3800,
            cpu_usec: 777,
            oom_kills: 2,
        })
    );
    fs::remove_file(root.join("memory.current")).expect("removed");
    assert_eq!(read(&root), None);
    let _ = fs::remove_dir_all(root);
}

#[test]
fn reads_the_totals_of_the_machine() {
    let root = folder("machine");
    fs::write(
        root.join("meminfo"),
        "MemTotal:        8000 kB\nMemFree:  10 kB\nMemAvailable:    2000 kB\nSwapTotal:  1000 kB\nSwapFree:   400 kB\n",
    )
    .expect("meminfo");
    fs::write(
        root.join("stat"),
        "cpu  100 0 50 800 50 0 0 0 0 0\ncpu0 50 0 25 400 25 0 0 0\ncpu1 50 0 25 400 25 0 0 0\nintr 1\n",
    )
    .expect("stat");
    let machine = machine(&root).expect("machine");
    assert_eq!(machine.total, 8000 * 1024);
    assert_eq!(machine.used(), 6000 * 1024);
    assert_eq!(machine.swap_used(), 600 * 1024);
    assert_eq!((machine.busy, machine.all, machine.cores), (150, 1000, 2));
    assert_eq!(super::machine(&root.join("missing")), None);
    let _ = fs::remove_dir_all(root);
}

#[test]
fn names_the_processes_that_use_the_most_memory() {
    let root = folder("processes");
    for (pid, name, rss, cgroup) in [
        (10, "nas-os-axum", 50_000, "0::/system.slice/nas-os.service"),
        (11, "helper", 90_000, "0::/system.slice/nas-os.service"),
        (12, "other", 900_000, "0::/system.slice/cron.service"),
    ] {
        let dir = root.join(pid.to_string());
        fs::create_dir_all(&dir).expect("process");
        fs::write(
            dir.join("status"),
            format!("Name:\t{name}\nVmRSS:\t{rss} kB\n"),
        )
        .expect("status");
        fs::write(
            dir.join("stat"),
            format!("{pid} ({name}) S 1 1 1 0 -1 0 0 0 0 0 250 50 0 0 20 0 1 0 100"),
        )
        .expect("stat");
        fs::write(dir.join("cgroup"), format!("{cgroup}\n")).expect("cgroup");
    }
    fs::create_dir_all(root.join("self")).expect("not a process");

    let inside = top_processes(&root, Some("nas-os.service"), 5);
    assert_eq!(
        inside,
        [
            ProcessUse {
                pid: 11,
                name: "helper".into(),
                memory: 90_000 * 1024,
                cpu_time_ms: 3000,
            },
            ProcessUse {
                pid: 10,
                name: "nas-os-axum".into(),
                memory: 50_000 * 1024,
                cpu_time_ms: 3000,
            },
        ]
    );
    let all = top_processes(&root, None, 1);
    assert_eq!(all.len(), 1);
    assert_eq!(all[0].name, "other");
    let _ = fs::remove_dir_all(root);
}

#[test]
fn every_kind_reads_back_from_its_name() {
    for kind in [
        Kind::Machine,
        Kind::Swap,
        Kind::Launcher,
        Kind::Gateway,
        Kind::Engine,
        Kind::Trace,
        Kind::App,
        Kind::Service,
        Kind::System,
        Kind::Other,
    ] {
        assert_eq!(Kind::parse(kind.as_str()), kind);
    }
    assert_eq!(Kind::parse("unknown"), Kind::Other);
}
