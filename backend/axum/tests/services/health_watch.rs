use super::*;
use tokio::net::UnixListener;

#[test]
fn notifies_after_three_misses_and_then_once_an_hour() {
    let mut watch = Watch::default();
    let start = Instant::now();
    assert!(!watch.observe("app", false, start));
    assert!(!watch.observe("app", false, start));
    assert!(watch.observe("app", false, start), "third miss");
    assert!(!watch.observe("app", false, start + Duration::from_secs(60)));
    assert!(watch.observe("app", false, start + QUIET), "an hour later");

    assert!(!watch.observe("app", true, start + QUIET));
    assert!(
        !watch.observe("app", false, start + QUIET),
        "counting starts again"
    );
    assert!(!watch.observe("other", false, start));
    watch.keep_only(&["app".to_owned()]);
    assert!(
        !watch.observe("other", false, start),
        "forgotten, counts from one"
    );
}

#[tokio::test]
async fn a_process_answers_with_any_status_and_a_silent_one_does_not() {
    let dir = std::env::temp_dir().join(format!("nas-health-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("folder");

    let speaking = dir.join("speaking.sock");
    let listener = UnixListener::bind(&speaking).expect("socket");
    tokio::spawn(async move {
        let app = axum::Router::new();
        axum::serve(listener, app).await.expect("server");
    });
    assert!(answers(&speaking).await, "a 404 is an answer");

    let silent = dir.join("silent.sock");
    let listener = UnixListener::bind(&silent).expect("socket");
    tokio::spawn(async move {
        let mut held = Vec::new();
        while let Ok((stream, _)) = listener.accept().await {
            held.push(stream);
        }
    });
    assert!(!answers(&silent).await);
    assert!(!answers(&dir.join("missing.sock")).await);
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn refuses_to_recover_what_is_not_an_application() {
    let refused = recover("../etc").await.unwrap_err();
    assert_eq!(refused.0, axum::http::StatusCode::BAD_REQUEST);
}
