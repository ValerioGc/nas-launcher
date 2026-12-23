use super::*;
use axum::http::HeaderValue;

fn headers(pairs: &[(header::HeaderName, &'static str)]) -> HeaderMap {
    let mut headers = HeaderMap::new();
    for (name, value) in pairs {
        headers.insert(name.clone(), HeaderValue::from_static(value));
    }
    headers
}

/// One test, because the counts live in the memory of the process.
#[tokio::test]
async fn counts_the_requests_only_while_the_tracing_runs() {
    configure(false, 2000);
    assert!(!measured(&HeaderMap::new()), "off");
    take();

    configure(true, 100);
    assert!(measured(&HeaderMap::new()));
    assert!(measured(&headers(&[(header::CONTENT_LENGTH, "1024")])));
    assert!(!measured(&headers(&[(header::CONTENT_LENGTH, "5000000")])));
    assert!(!measured(&headers(&[(
        header::TRANSFER_ENCODING,
        "chunked"
    )])));
    assert!(!measured(&headers(&[(header::UPGRADE, "websocket")])));

    record("nas-file-manager", Duration::from_millis(40), false);
    record("nas-file-manager", Duration::from_millis(250), true);
    record("nas-text-editor", Duration::from_millis(5), false);
    let counts = take();
    let files = counts
        .iter()
        .find(|(app, _)| app == "nas-file-manager")
        .map(|(_, counts)| counts.clone())
        .expect("counted");
    assert_eq!(
        files,
        Requests {
            count: 2,
            slow: 1,
            failed: 1,
            total_ms: 290,
            max_ms: 250,
        }
    );
    assert!(counts.iter().any(|(app, _)| app == "nas-text-editor"));
    assert!(take().is_empty(), "emptied");

    record("nas-file-manager", Duration::from_millis(1), false);
    flush(false).await;
    assert!(take().is_empty(), "dropped when the tracing stops");
    assert!(!measured(&HeaderMap::new()));
}

#[tokio::test]
async fn the_tracing_runs_while_its_runtime_folder_exists() {
    assert_eq!(
        runtime(),
        std::env::var_os("NAS_TRACE_RUNTIME")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(RUNTIME))
    );
    assert_eq!(running().await, runtime().is_dir());
}
