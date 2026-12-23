use super::*;

#[tokio::test]
async fn the_launcher_token_comes_from_its_credential_and_otherwise_from_a_development_file() {
    let directory = std::env::temp_dir().join(format!("nas-os-credentials-{}", std::process::id()));
    std::fs::create_dir_all(&directory).expect("temporary directory");
    let development = directory.join("development-token");
    std::fs::write(&development, " ghp_development \n").expect("development token");

    unsafe {
        std::env::remove_var("CREDENTIALS_DIRECTORY");
        std::env::set_var("NAS_LAUNCHER_TOKEN_PATH", &development);
    }
    assert_eq!(launcher().await.as_deref(), Some("ghp_development"));

    std::fs::write(directory.join(LAUNCHER_CREDENTIAL), "ghp_credential").expect("credential");
    unsafe {
        std::env::set_var("CREDENTIALS_DIRECTORY", &directory);
    }
    assert_eq!(launcher().await.as_deref(), Some("ghp_credential"));

    std::fs::write(directory.join(LAUNCHER_CREDENTIAL), "  \n").expect("credential");
    std::fs::remove_file(&development).expect("development token");
    assert_eq!(launcher().await, None);

    unsafe {
        std::env::remove_var("CREDENTIALS_DIRECTORY");
        std::env::remove_var("NAS_LAUNCHER_TOKEN_PATH");
    }
    std::fs::remove_dir_all(&directory).expect("cleanup");
}

#[test]
fn a_token_is_one_word_of_printable_characters() {
    assert!(validate("ghp_abc123").is_ok());
    assert!(validate("").is_err());
    assert!(validate("two words").is_err());
    assert!(validate("line\nbreak").is_err());
    assert!(validate(&"x".repeat(513)).is_err());
}

#[tokio::test]
async fn the_token_left_for_the_root_unit_is_readable_by_the_launcher_only() {
    use std::os::unix::fs::PermissionsExt;

    let path = std::env::temp_dir().join(format!("nas-os-token-{}", std::process::id()));
    keep(&path, "ghp_new").await.expect("written");

    assert_eq!(std::fs::read_to_string(&path).expect("token"), "ghp_new");
    let mode = std::fs::metadata(&path)
        .expect("metadata")
        .permissions()
        .mode();
    assert_eq!(mode & 0o777, 0o600);
    std::fs::remove_file(&path).expect("cleanup");
}

#[tokio::test]
async fn an_application_reads_its_own_token_and_lists_only_those_set() {
    let folder = std::env::temp_dir().join(format!("nas-os-app-tokens-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    let changes = BTreeMap::from([
        (
            "nas-picture-manager".to_owned(),
            Some("ghp_pictures".to_owned()),
        ),
        ("nas-text-editor".to_owned(), Some("ghp_text".to_owned())),
    ]);
    write_apps(&folder, &changes).await.expect("written");
    std::fs::write(
        folder.join(format!("{APP_CREDENTIAL}nas-mail-client")),
        " \n",
    )
    .expect("blank");
    std::fs::write(folder.join(format!("{APP_CREDENTIAL}bad id")), "ghp_x").expect("odd");
    std::fs::write(folder.join(LAUNCHER_CREDENTIAL), "ghp_shared").expect("shared");

    assert_eq!(
        app_in(&folder, "nas-picture-manager").await.as_deref(),
        Some("ghp_pictures")
    );
    assert_eq!(app_in(&folder, "nas-mail-client").await, None);
    assert_eq!(app_in(&folder, "../launcher-token").await, None);
    assert_eq!(
        apps_in(&folder).await,
        ["nas-picture-manager", "nas-text-editor"]
    );

    write_apps(
        &folder,
        &BTreeMap::from([
            ("nas-text-editor".to_owned(), None),
            ("nas-never-set".to_owned(), None),
        ]),
    )
    .await
    .expect("removed");
    assert_eq!(apps_in(&folder).await, ["nas-picture-manager"]);
    assert!(apps_in(&folder.join("missing")).await.is_empty());
    std::fs::remove_dir_all(&folder).expect("cleanup");
}

#[test]
fn a_request_names_each_change_on_a_line_and_refuses_what_is_not_valid() {
    let changes = TokenChanges {
        shared: Some("ghp_shared".to_owned()),
        apps: BTreeMap::from([
            (
                "nas-picture-manager".to_owned(),
                Some("ghp_pictures".to_owned()),
            ),
            ("nas-text-editor".to_owned(), None),
        ]),
    };
    assert_eq!(
        request(&changes).expect("request"),
        "* ghp_shared\nnas-picture-manager ghp_pictures\nnas-text-editor\n"
    );

    assert!(request(&TokenChanges::default()).is_err());
    let odd_id = TokenChanges {
        apps: BTreeMap::from([("two words".to_owned(), None)]),
        ..TokenChanges::default()
    };
    assert!(request(&odd_id).is_err());
    let odd_token = TokenChanges {
        apps: BTreeMap::from([("nas-text-editor".to_owned(), Some("two words".to_owned()))]),
        ..TokenChanges::default()
    };
    assert!(request(&odd_token).is_err());
    let odd_shared = TokenChanges {
        shared: Some(String::new()),
        ..TokenChanges::default()
    };
    assert!(request(&odd_shared).is_err());
    let many = TokenChanges {
        apps: (0..65)
            .map(|index| (format!("app-{index}"), None))
            .collect(),
        ..TokenChanges::default()
    };
    assert!(request(&many).is_err());
}
