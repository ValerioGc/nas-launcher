use super::*;

const ID: &str = "c-0123456789ab";

#[test]
fn only_the_identifiers_the_launcher_makes_name_a_credential() {
    assert!(valid_id(ID));
    for wrong in [
        "",
        "c-",
        "c-0123456789AB",
        "c-0123456789abc",
        "n-0123456789ab",
        "c-../../../e",
    ] {
        assert!(!valid_id(wrong), "{wrong}");
    }
    assert_eq!(credential_name(ID), "nas-os.cloud-c-0123456789ab");
}

#[test]
fn a_request_with_strange_credentials_is_refused() {
    let seal = |id: &str, credentials: &str| CloudCredential::CloudSeal {
        id: id.to_owned(),
        credentials: credentials.to_owned(),
    };
    assert!(validate(&seal(ID, r#"{"refreshToken":"x"}"#)).is_ok());
    for wrong in ["", "a\nb", &"x".repeat(LONGEST + 1)] {
        assert!(validate(&seal(ID, wrong)).is_err());
    }
    assert!(validate(&seal("c-x", "text")).is_err());
    assert!(run(&CloudCredential::CloudForget {
        id: "../etc".to_owned()
    })
    .is_err());
}

#[test]
fn the_request_travels_as_the_helper_reads_it() {
    let text = r#"{"op":"cloudForget","id":"c-0123456789ab"}"#;
    let read: CloudCredential = serde_json::from_str(text).expect("request");
    assert_eq!(serde_json::to_string(&read).expect("text"), text);
}
