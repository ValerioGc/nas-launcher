use super::*;

#[test]
fn only_failures_nobody_was_told_about_are_kept() {
    let listed = r#"[
        {"unit":"clamav-freshclam.service","load":"loaded","active":"failed","sub":"failed","description":"x"},
        {"unit":"nas-app@nas-mail-client.service","load":"loaded","active":"failed","sub":"failed","description":"x"},
        {"unit":"nas-os-apt@refresh.service","load":"loaded","active":"failed","sub":"failed","description":"x"},
        {"unit":"nas-os-apt@upgrade.service","load":"loaded","active":"failed","sub":"failed","description":"x"},
        {"unit":"nas-os-storage-smart.service","load":"loaded","active":"failed","sub":"failed","description":"x"},
        {"unit":"nas-os-terminal@1.service","load":"loaded","active":"failed","sub":"failed","description":"x"},
        {"unit":"mnt-share.mount","load":"loaded","active":"failed","sub":"failed","description":"x"},
        {"unit":"session-3.scope","load":"loaded","active":"failed","sub":"failed","description":"x"}
    ]"#;
    assert_eq!(
        parse_failed(listed).expect("units"),
        [
            "clamav-freshclam.service",
            "nas-app@nas-mail-client.service",
            "nas-os-apt@refresh.service",
            "mnt-share.mount",
        ]
    );
    assert!(parse_failed("[]\n").expect("none").is_empty());
    assert!(parse_failed("").is_err());
}

#[test]
fn a_unit_that_starts_over_and_over_is_a_loop() {
    let before = parse_restarts(
        "Id=nas-app@one.service\nNRestarts=4\n\nNRestarts=0\nId=nas-cipher.service\n\nId=broken\n",
    );
    assert_eq!(before.len(), 2);
    let now = HashMap::from([
        ("nas-app@one.service".to_owned(), 7),
        ("nas-cipher.service".to_owned(), 2),
        ("nas-app@new.service".to_owned(), 9),
    ]);
    assert_eq!(looping(&before, &now), ["nas-app@one.service"]);
    // A start by hand sets the count back to zero.
    let reset = HashMap::from([("nas-app@one.service".to_owned(), 0)]);
    assert!(looping(&before, &reset).is_empty());
}

#[test]
fn a_unit_is_shown_by_the_name_the_interface_knows() {
    assert_eq!(shown("nas-app@nas-mail-client.service"), "nas-mail-client");
    assert_eq!(shown("nas-os-gateway.service"), "gateway");
    assert_eq!(shown("nas-cipher.service"), "nas-cipher");
    assert_eq!(shown("smbd.service"), "smbd.service");
}
