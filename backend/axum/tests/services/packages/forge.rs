use super::*;

#[test]
fn a_tag_and_a_version_are_the_same_thing() {
    assert_eq!(version("v1.2.3"), "1.2.3");
    assert_eq!(version(" 1.2.3 "), "1.2.3");
}

#[test]
fn versions_are_compared_by_number_and_not_by_text() {
    assert!(is_newer("1.10.0", "1.9.0"));
    assert!(!is_newer("1.9.0", "1.10.0"));
    assert!(!is_newer("1.2.3", "1.2.3"));
    assert!(is_newer("2.0.0", "1.99.99"));
    assert!(is_newer("1.2.1", "1.2"));
}

#[test]
fn an_unknown_version_is_older_than_every_release() {
    assert!(is_newer("0.0.1", ""));
    assert!(!is_newer("", "0.0.1"));
}

#[test]
fn the_token_travels_only_to_the_forges() {
    let token = Some("secret");
    assert_eq!(
        for_forge("https://api.github.com/repos/a/b/releases/assets/1", token),
        token
    );
    assert_eq!(
        for_forge("https://gitlab.com/a/b/-/releases/v1/downloads/x", token),
        token
    );
    assert_eq!(
        for_forge("https://downloads.example.com/x.tar.gz", token),
        None
    );
    assert_eq!(for_forge("http://api.github.com/x", token), None);
    assert_eq!(for_forge("not a url", token), None);
}

fn refusal(code: u16, headers: &[(&'static str, &'static str)], authorised: bool) -> String {
    let mut map = reqwest::header::HeaderMap::new();
    for (name, value) in headers {
        map.insert(*name, reqwest::header::HeaderValue::from_static(value));
    }
    describe(
        reqwest::StatusCode::from_u16(code).expect("a status"),
        &map,
        "a/b",
        "has no release",
        authorised,
    )
}

#[test]
fn a_refusal_never_blames_a_token_that_was_not_sent() {
    for code in [401, 403] {
        assert_eq!(
            refusal(code, &[], false),
            "a/b cannot be read without a token"
        );
    }
    assert_eq!(
        refusal(404, &[], false),
        "a/b has no release, or it is private and needs a token"
    );
}

#[test]
fn a_refusal_tells_a_bad_token_from_one_without_permission_or_sight() {
    assert_eq!(
        refusal(401, &[], true),
        "a/b refused the token, which is invalid or expired"
    );
    assert_eq!(
        refusal(403, &[], true),
        "the token has no permission to read a/b"
    );
    assert_eq!(
        refusal(404, &[], true),
        "a/b has no release, or the token cannot see it"
    );
}

#[test]
fn the_request_limit_is_not_taken_for_missing_permissions() {
    let anonymous =
        "the forge limit on anonymous requests stopped a/b, try again later or set a token";
    let exhausted = [("x-ratelimit-remaining", "0")];
    assert_eq!(refusal(403, &exhausted, false), anonymous);
    assert_eq!(
        refusal(403, &[("retry-after", "60")], false),
        "the forge limit on anonymous requests stopped a/b, try again in 1 minute or set a token"
    );
    assert_eq!(refusal(429, &[], false), anonymous);
    assert_eq!(
        refusal(403, &exhausted, true),
        "the forge limit on requests stopped a/b, try again later"
    );
    assert_eq!(
        refusal(403, &[("x-ratelimit-remaining", "12")], false),
        "a/b cannot be read without a token"
    );
}

#[test]
fn the_wait_comes_from_the_forge_and_is_told_in_whole_minutes() {
    let mut headers = reqwest::header::HeaderMap::new();
    assert_eq!(wait(&headers, 1_000), None);
    headers.insert("x-ratelimit-reset", "1600".parse().expect("a value"));
    assert_eq!(wait(&headers, 1_000), Some(Duration::from_secs(600)));
    assert_eq!(wait(&headers, 2_000), Some(Duration::ZERO));
    headers.insert("retry-after", "90".parse().expect("a value"));
    assert_eq!(wait(&headers, 1_000), Some(Duration::from_secs(90)));

    assert_eq!(
        limited("a/b", true, Some(Duration::from_secs(90))),
        "the forge limit on requests stopped a/b, try again in 2 minutes"
    );
    assert_eq!(
        limited("a/b", false, Some(Duration::ZERO)),
        "the forge limit on anonymous requests stopped a/b, try again in 1 minute or set a token"
    );
}

#[test]
fn a_release_is_used_again_only_while_it_is_recent_and_for_the_same_token() {
    let mut memory = Memory::default();
    let now = Instant::now();
    let anonymous = counted("https://api.example.com/a/b", None);
    let authorised = counted("https://api.example.com/a/b", Some("ghp_secret"));
    assert_ne!(anonymous, authorised);
    assert!(!authorised.contains("ghp_secret"));

    memory.keep(anonymous.clone(), now, published(&["a.tar.gz"]));
    let read = memory.release(&anonymous, now + RECENT, RECENT);
    assert_eq!(
        read.map(|release| release.version),
        Some("0.1.3".to_owned())
    );
    assert!(memory
        .release(&anonymous, now + RECENT + Duration::from_secs(1), RECENT)
        .is_none());
    assert!(memory.release(&authorised, now, RECENT).is_none());
}

#[test]
fn a_stopped_forge_is_not_asked_again_until_its_limit_is_over() {
    let mut memory = Memory::default();
    let now = Instant::now();
    let key = counted("https://api.example.com", None);
    assert_eq!(memory.stopped(&key, now), None);

    memory.stop(key.clone(), now + Duration::from_secs(120));
    assert_eq!(
        memory.stopped(&key, now + Duration::from_secs(20)),
        Some(Duration::from_secs(100))
    );
    assert_eq!(memory.stopped(&key, now + Duration::from_secs(120)), None);
    assert_eq!(
        memory.stopped(&counted("https://api.example.com", Some("t")), now),
        None
    );
}

#[test]
fn without_a_token_the_public_address_of_an_asset_is_downloaded() {
    let answer = serde_json::json!({
        "tag_name": "v1.0.0",
        "assets": [
            {
                "name": "a.tar.gz",
                "url": "https://api.github.com/repos/o/a/releases/assets/1",
                "browser_download_url": "https://github.com/o/a/releases/download/v1.0.0/a.tar.gz"
            },
            { "name": "a.tar.gz.sha256", "url": "https://api.github.com/repos/o/a/releases/assets/2" }
        ]
    });
    let release = || serde_json::from_value::<GithubRelease>(answer.clone()).expect("a release");
    let urls = |assets: Vec<Asset>| {
        assets
            .into_iter()
            .map(|asset| asset.url)
            .collect::<Vec<_>>()
    };

    assert_eq!(
        urls(github_assets(release().assets, false)),
        [
            "https://github.com/o/a/releases/download/v1.0.0/a.tar.gz",
            "https://api.github.com/repos/o/a/releases/assets/2"
        ]
    );
    assert_eq!(
        urls(github_assets(release().assets, true)),
        [
            "https://api.github.com/repos/o/a/releases/assets/1",
            "https://api.github.com/repos/o/a/releases/assets/2"
        ]
    );
}

#[test]
fn a_failure_of_the_forge_is_not_a_refusal() {
    assert_eq!(
        refusal(503, &[], true),
        "the forge failed on a/b (503), try again later"
    );
    assert_eq!(refusal(418, &[], false), "a/b answered 418");
}

fn published(names: &[&str]) -> Release {
    Release {
        version: "0.1.3".to_owned(),
        assets: names
            .iter()
            .map(|name| Asset {
                name: (*name).to_owned(),
                url: format!("https://example.com/{name}"),
            })
            .collect(),
    }
}

#[test]
fn an_asset_named_with_other_case_or_separators_is_still_found_when_it_is_the_only_one() {
    let release = published(&[
        "disk-manager-0.1.3-linux-x64.tar.gz",
        "disk-manager-0.1.3-linux-x64.tar.gz.sha256",
        "SHA256SUMS.txt",
    ]);
    let found = release
        .asset_like("diskManager-0.1.3-linux-x64.tar.gz")
        .expect("the asset");
    assert_eq!(found.name, "disk-manager-0.1.3-linux-x64.tar.gz");
    assert!(release.asset(&format!("{}.sha256", found.name)).is_some());

    assert!(release
        .asset_like("photos-0.1.3-linux-x64.tar.gz")
        .is_none());
    let twice = published(&["disk-manager-1.tar.gz", "disk_manager-1.tar.gz"]);
    assert!(twice.asset_like("diskManager-1.tar.gz").is_none());
    assert_eq!(
        twice
            .asset_like("disk_manager-1.tar.gz")
            .map(|asset| asset.name.as_str()),
        Some("disk_manager-1.tar.gz")
    );
}
