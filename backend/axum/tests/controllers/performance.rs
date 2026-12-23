use super::*;

#[tokio::test]
async fn refuses_an_unknown_range_before_reading_anything() {
    let refused = series(
        Path("machine".to_owned()),
        Query(SeriesQuery {
            range: Some("year".to_owned()),
        }),
    )
    .await
    .unwrap_err();
    assert_eq!(refused.0, StatusCode::BAD_REQUEST);
}
