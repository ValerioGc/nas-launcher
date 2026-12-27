use super::*;

fn step(kind: OperationStepKind, name: &str, progress: f64) -> OperationStep {
    OperationStep {
        kind,
        name: Some(name.to_owned()),
        progress: Some(progress),
    }
}

#[test]
fn reads_what_apt_is_doing_and_never_goes_back() {
    let lines = [
        (
            "dlstatus:3:50:Retrieving file 3 of 12 (4s remaining)",
            12.5,
            step(OperationStepKind::Download, "3/12", 50.0),
        ),
        (
            "pmstatus:libclamav12:20:Unpacking libclamav12 (amd64)",
            32.0,
            step(OperationStepKind::Unpack, "libclamav12", 20.0),
        ),
        (
            "pmstatus:clamav-freshclam:80:Configuring clamav-freshclam (amd64)",
            53.0,
            step(OperationStepKind::Configure, "clamav-freshclam", 80.0),
        ),
        (
            "pmstatus:man-db:100:Running post-installation trigger man-db",
            60.0,
            step(OperationStepKind::Configure, "man-db", 100.0),
        ),
    ];
    let mut text = String::new();
    for (line, percent, expected) in lines {
        text.push_str(line);
        text.push('\n');
        assert_eq!(packages(&text), Some((percent, expected.clone())));
        // Neither dpkg starting again nor a line still being written hides the step.
        assert_eq!(
            packages(&format!(
                "{text}pmstatus:dpkg-exec:84:Running dpkg\npmstatus:x:8"
            )),
            Some((percent, expected))
        );
    }
}

#[test]
fn a_download_without_a_count_has_no_name_and_invalid_values_are_ignored() {
    let (_, step) = packages("dlstatus:1:20:Downloading").expect("step");
    assert_eq!(step.name, None);
    for text in [
        "",
        "invalid",
        "pmerror:x:90:failure",
        "pmstatus:x:NaN:test",
        "pmstatus:x:101:test",
    ] {
        assert_eq!(packages(text), None, "{text}");
    }
}

#[test]
fn follows_each_database_from_its_download_to_its_check() {
    let mut updater = Freshclam::default();
    let mut last = -1.0;
    for (line, expected) in [
        ("ClamAV update process started at Sun Dec 27", None),
        ("Time:    0.1s [ ]      0B/6.00KiB", None),
        (
            "Sun Dec 27 19:30:00 2026 -> daily database available for download (remote version: 1)",
            Some(step(OperationStepKind::Signatures, "daily", 0.0)),
        ),
        (
            "\u{1b}[?7lTime:    1.0s, ETA:    1.0s [===>   ]   31.25MiB/62.50MiB",
            Some(step(OperationStepKind::Signatures, "daily", 50.0)),
        ),
        (
            "Testing database: '/var/lib/clamav/tmp/daily.cvd' ...",
            Some(step(OperationStepKind::Verify, "daily", 0.0)),
        ),
        ("Database test passed.", None),
        (
            "daily.cvd updated (version: 1, sigs: 2)",
            Some(step(OperationStepKind::Verify, "daily", 100.0)),
        ),
        (
            "main.cvd database is up-to-date (version: 62, sigs: 6)",
            Some(step(OperationStepKind::Verify, "main", 100.0)),
        ),
        (
            "bytecode database is up-to-date (version: 335)",
            Some(step(OperationStepKind::Verify, "bytecode", 100.0)),
        ),
        ("other database available for download", None),
    ] {
        let read = updater.read(line);
        assert_eq!(read, expected, "{line}");
        if let Some(step) = read {
            let percent = signatures(&step);
            assert!(percent > last, "{line}");
            last = percent;
        }
    }
    assert_eq!(last, 100.0);
}

#[test]
fn reads_the_meter_in_every_unit() {
    let line = |amounts: &str| format!("Time:  1.0s, ETA:  1.0s [=>  ] {amounts}");
    assert_eq!(meter(&line("  512B/1.00KiB")), Some(50.0));
    assert_eq!(meter(&line("  1.00KiB/1.00MiB")), Some(100.0 / 1024.0));
    for text in ["", "[ ] 1/2", &line("0B/0B"), &line("half/whole")] {
        assert_eq!(meter(text), None, "{text}");
    }
}
