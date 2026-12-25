use super::*;

#[test]
fn a_failed_hostname_unit_reports_the_reason_its_helper_wrote() {
    let failure = hostname_outcome(
        Err("exit status 1".to_owned()),
        Some("original system state is missing\n"),
    )
    .unwrap_err();
    assert_eq!(
        failure.1,
        "cannot apply the NAS hostname: original system state is missing"
    );
}

#[test]
fn without_a_written_reason_the_unit_error_explains_the_failure() {
    let failure = hostname_outcome(Err("exit status 1".to_owned()), Some("  ")).unwrap_err();
    assert_eq!(failure.1, "cannot apply the NAS hostname: exit status 1");
    let failure = hostname_outcome(Err("timed out".to_owned()), None).unwrap_err();
    assert_eq!(failure.1, "cannot apply the NAS hostname: timed out");
}

#[test]
fn a_hostname_applied_without_errors_is_accepted() {
    assert!(hostname_outcome(Ok(()), None).is_ok());
    assert!(hostname_outcome(Ok(()), Some("")).is_err());
}

#[test]
fn the_name_of_the_machine_is_kept_only_when_the_nas_can_have_it() {
    assert_eq!(machine_name("10\n").as_deref(), Some("10"));
    assert_eq!(
        machine_name("nas-valerio\n").as_deref(),
        Some("nas-valerio")
    );
    for name in ["", "\n", "-nas", "nas-", "nas.home", &"n".repeat(64)] {
        assert_eq!(machine_name(name), None, "{name}");
    }
}
