use super::*;
use crate::services::{cloud::CloudProvider, database};
use axum::http::{HeaderValue, StatusCode};

#[tokio::test]
async fn the_secret_of_the_client_travels_only_over_https() {
    let cloud = Cloud::new(database::open_in_memory().await.expect("db"));
    let connect = || {
        ValidJson(CloudRequest::CloudConnect {
            name: Some("Drive".to_owned()),
            provider: CloudProvider::GoogleDrive,
            client_id: "id".to_owned(),
            client_secret: "secret".to_owned(),
        })
    };
    let refused = request(State(cloud.clone()), HeaderMap::new(), connect()).await;
    assert_eq!(refused.expect_err("refused").0, StatusCode::FORBIDDEN);

    let mut headers = HeaderMap::new();
    headers.insert(
        crate::controllers::storage::SECURE_HEADER,
        HeaderValue::from_static("1"),
    );
    let off = request(State(cloud.clone()), headers, connect()).await;
    assert_eq!(off.expect_err("off").1, "cloud_off");

    let disks = list(State(cloud.clone())).await.expect("disks").0;
    assert!(!disks.available);
    let usage = usage(State(cloud), Path("c-0123456789ab".to_owned())).await;
    assert_eq!(usage.expect_err("off").0, StatusCode::SERVICE_UNAVAILABLE);
}
