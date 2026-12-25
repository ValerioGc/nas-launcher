use super::*;

fn database(seconds: &str) -> Vec<u8> {
    let mut bytes = format!(
        "ClamAV-VDB:24 Dec 2026 09-21 +0000:27861:2078430:90:5f1c:signature:builder:{seconds}"
    )
    .into_bytes();
    bytes.resize(512, b' ');
    bytes.extend_from_slice(&[0x1f, 0x8b, 0xff, 0x00]);
    bytes
}

#[tokio::test]
async fn the_newest_daily_database_gives_the_date() {
    let folder = std::env::temp_dir().join(format!("nas-definitions-{}", std::process::id()));
    std::fs::create_dir_all(&folder).expect("folder");
    assert_eq!(updated_at(&folder).await, None, "nothing downloaded yet");

    std::fs::write(folder.join("daily.cvd"), database("1700000000")).expect("cvd");
    assert_eq!(updated_at(&folder).await, Some(1_700_000_000_000));
    std::fs::write(folder.join("daily.cld"), database("1700086400")).expect("cld");
    assert_eq!(updated_at(&folder).await, Some(1_700_086_400_000));

    std::fs::write(folder.join("daily.cld"), "cut short").expect("cld");
    assert_eq!(updated_at(&folder).await, Some(1_700_000_000_000));
    std::fs::write(folder.join("daily.cvd"), database("soon")).expect("cvd");
    assert_eq!(updated_at(&folder).await, None);
    std::fs::remove_dir_all(&folder).expect("removed");
}

#[test]
fn signatures_are_old_after_a_week() {
    let day = 24 * 60 * 60 * 1000;
    assert!(!outdated(0, 7 * day));
    assert!(outdated(0, 7 * day + 1));
    assert!(!outdated(10 * day, 0), "a clock that is behind");
}
