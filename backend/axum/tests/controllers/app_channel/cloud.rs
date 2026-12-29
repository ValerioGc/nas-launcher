use super::*;
use crate::services::cloud::{fake::Fake, CloudProvider, CloudRequest};
use axum::{body::to_bytes, http::Method};
use serde_json::Value;
use tower::ServiceExt;

async fn ask(
    router: &Router,
    method: Method,
    path: &str,
    body: impl Into<Body>,
) -> (StatusCode, Vec<u8>) {
    let answer = router
        .clone()
        .oneshot(
            Request::builder()
                .method(method)
                .uri(path)
                .header("content-type", "application/json")
                .body(body.into())
                .expect("request"),
        )
        .await
        .expect("answer");
    let status = answer.status();
    let body = to_bytes(answer.into_body(), usize::MAX)
        .await
        .expect("body");
    (status, body.to_vec())
}

fn read(body: &[u8]) -> Value {
    serde_json::from_slice(body).expect("json")
}

#[test]
fn reading_does_not_allow_writing() {
    use CloudAccess::{Read, Write};
    assert!(grants(Some(Read), Read) && grants(Some(Write), Read) && grants(Some(Write), Write));
    assert!(!grants(Some(Read), Write) && !grants(None, Read) && !grants(None, Write));
}

#[tokio::test]
async fn an_application_without_the_permission_reaches_no_file() {
    let state = AppState::new(
        crate::services::database::open_in_memory()
            .await
            .expect("db"),
    );
    let router = routes()
        .layer(Extension(Caller("nas-unknown".to_owned())))
        .with_state(state);
    for (method, path) in [
        (Method::GET, "/api/cloud"),
        (Method::GET, "/api/cloud/c-0123456789ab/usage"),
        (Method::GET, "/api/cloud/c-0123456789ab/files"),
        (Method::GET, "/api/cloud/c-0123456789ab/files/x/content"),
        (
            Method::POST,
            "/api/cloud/c-0123456789ab/files?name=a&size=1",
        ),
        (Method::DELETE, "/api/cloud/c-0123456789ab/files/x"),
        (Method::POST, "/api/cloud/c-0123456789ab/folders"),
    ] {
        let (status, _) = ask(&router, method, path, "").await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{path}");
    }
}

#[tokio::test]
async fn the_files_of_a_disk_are_written_listed_read_and_removed() {
    let folder = std::env::temp_dir().join(format!("nas-cloud-channel-{}", std::process::id()));
    let fake = Fake::start().await;
    let cloud = fake.cloud(folder.clone()).await;
    let connect = CloudRequest::CloudConnect {
        name: Some("Drive".to_owned()),
        provider: CloudProvider::GoogleDrive,
        client_id: "client.apps".to_owned(),
        client_secret: "client-secret".to_owned(),
    };
    cloud.request(connect).await.expect("started");
    while cloud.list().await.expect("disks").disks.is_empty() {
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    }
    let db = crate::services::database::open_in_memory()
        .await
        .expect("db");
    let state = AppState {
        cloud,
        ..AppState::new(db)
    };
    let router = reading()
        .merge(writing())
        // As in `http::routes`, where the uploads must not meet the limit of the other requests.
        .layer(axum::extract::DefaultBodyLimit::max(32 * 1024))
        .with_state(state);

    let (_, body) = ask(&router, Method::GET, "/api/cloud", "").await;
    let base = format!("/api/cloud/{}", read(&body)[0]["id"].as_str().expect("id"));
    let (status, body) = ask(&router, Method::GET, &format!("{base}/usage"), "").await;
    assert_eq!(
        (status, &read(&body)["total"]),
        (StatusCode::OK, &Value::from(1000))
    );

    let (_, body) = ask(
        &router,
        Method::POST,
        &format!("{base}/folders"),
        r#"{"name":"Foto"}"#,
    )
    .await;
    let parent = read(&body)["id"].as_str().expect("folder").to_owned();
    let path = format!("{base}/files?parent={parent}&name=una%20foto.jpg&size=4&note=n");
    let (status, body) = ask(&router, Method::POST, &path, "four").await;
    assert_eq!(status, StatusCode::OK);
    let file = read(&body)["id"].as_str().expect("file").to_owned();
    assert_eq!(read(&body)["name"], "una foto.jpg");

    let (_, body) = ask(
        &router,
        Method::GET,
        &format!("{base}/files?folder={parent}"),
        "",
    )
    .await;
    assert_eq!(read(&body)["files"][0]["note"], "n");
    let (_, body) = ask(
        &router,
        Method::GET,
        &format!("{base}/files/{file}/content"),
        "",
    )
    .await;
    assert_eq!(body, b"four");

    let path = format!("{base}/files?parent={parent}&name=large&size=100000&replace={file}");
    let (status, body) = ask(&router, Method::POST, &path, vec![b'x'; 100_000]).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(read(&body)["size"], 100_000);

    let (status, _) = ask(&router, Method::DELETE, &format!("{base}/files/{file}"), "").await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert_eq!(fake.names(), ["Drive", "Foto"]);

    for (method, path) in [
        (Method::GET, format!("{base}/files?folder=a%2Fb")),
        (Method::GET, format!("{base}/files/a%3Fb/content")),
        (Method::DELETE, format!("{base}/files/..%2Fabout")),
    ] {
        let (status, body) = ask(&router, method, &path, "").await;
        assert_eq!(
            (status, &read(&body)["error"]),
            (StatusCode::NOT_FOUND, &Value::from("cloud_missing"))
        );
    }
    std::fs::remove_dir_all(folder).expect("removed");
}
