use super::*;
use crate::services::cloud::fake::Fake;

const TOKEN: &str = "access-0";

fn file(name: &str, size: usize) -> NewFile {
    NewFile {
        parent: None,
        name: name.to_owned(),
        size: size as u64,
        modified: None,
        note: None,
        replace: None,
    }
}

#[test]
fn the_times_of_drive_are_read_and_written() {
    for (text, at) in [
        ("1970-01-01T00:00:00.000Z", 0),
        ("2024-02-29T23:59:59.999Z", 1_709_251_199_999),
        ("2026-12-25T10:20:30.123Z", 1_798_194_030_123),
        ("1969-12-31T23:59:59.000Z", -1000),
    ] {
        assert_eq!(milliseconds(text), Some(at), "{text}");
        assert_eq!(timestamp(at), text);
    }
    assert_eq!(
        milliseconds("2026-12-25T10:20:30Z"),
        Some(1_798_194_030_000)
    );
    for wrong in ["", "yesterday", "2026-13-01T00:00:00Z", "2026-12-25T10:20Z"] {
        assert_eq!(milliseconds(wrong), None, "{wrong}");
    }
}

#[test]
fn a_refusal_says_what_happened_and_whether_to_try_again() {
    for (status, reason, expected) in [
        (403, "storageQuotaExceeded", (Failure::Full, false)),
        (403, "dailyLimitExceeded", (Failure::Limit, false)),
        (403, "userRateLimitExceeded", (Failure::Limit, true)),
        (403, "accessNotConfigured", (Failure::ApiDisabled, false)),
        (403, "forbidden", (Failure::Refused, false)),
        (401, "authError", (Failure::Unauthorized, false)),
        (404, "notFound", (Failure::Missing, false)),
        (429, "", (Failure::Limit, true)),
        (503, "backendError", (Failure::Offline, true)),
    ] {
        let status = StatusCode::from_u16(status).expect("status");
        assert_eq!(meaning(status, reason), expected, "{status} {reason}");
    }
}

#[test]
fn a_name_never_leaves_the_quotes_of_a_search() {
    assert_eq!(quoted(r"it's \ here"), r"it\'s \\ here");
}

#[tokio::test]
async fn a_busy_service_is_asked_again_and_a_refusal_is_not() {
    let fake = Fake::start().await;
    let google = fake.google();
    fake.drive().refusals = vec![(503, "backendError"), (429, "rateLimitExceeded")];
    assert_eq!(google.usage(TOKEN).await.expect("usage").used, 250);

    fake.drive().refusals = vec![(403, "forbidden"), (503, "backendError")];
    assert_eq!(google.usage(TOKEN).await, Err(Failure::Refused));
    assert_eq!(fake.drive().refusals.len(), 1);

    fake.drive().refusals = vec![(503, "backendError"); 6];
    assert_eq!(google.usage(TOKEN).await, Err(Failure::Offline));
}

#[tokio::test]
async fn an_unreachable_service_is_offline() {
    let mut google = Fake::start().await.google();
    google.api = "http://127.0.0.1:1".to_owned();
    google.accounts = google.api.clone();
    let client = Client {
        id: "client.apps",
        secret: "client-secret",
    };
    assert_eq!(google.usage(TOKEN).await, Err(Failure::Offline));
    assert_eq!(
        google.download(TOKEN, "x").await.err(),
        Some(Failure::Offline)
    );
    assert_eq!(google.device(client).await.err(), Some(Failure::Offline));
}

#[tokio::test]
async fn a_folder_is_made_once() {
    let fake = Fake::start().await;
    let google = fake.google();
    let first = google.folder(TOKEN, "root", "NAS").await.expect("made");
    assert!(first.folder);
    let second = google.folder(TOKEN, "root", "NAS").await.expect("found");
    assert_eq!(first.id, second.id);
    assert_eq!(fake.names(), ["NAS"]);

    assert_eq!(google.has_folder(TOKEN, &first.id).await, Ok(true));
    google.trash(TOKEN, &first.id).await.expect("trashed");
    assert_eq!(google.has_folder(TOKEN, &first.id).await, Ok(false));
    assert_eq!(google.has_folder(TOKEN, "gone").await, Ok(false));
}

#[tokio::test]
async fn a_chunk_that_arrives_in_part_goes_on_from_the_last_byte() {
    let fake = Fake::start().await;
    let google = fake.google();
    let content = Bytes::from(vec![7_u8; 1000]);
    let session = google
        .open(TOKEN, "root", &file("a.bin", 1000))
        .await
        .expect("session");
    fake.drive().halves = 3;
    let step = google
        .chunk(&session, content.clone(), 0, 1000)
        .await
        .expect("sent");
    let Step::Done(entry) = step else {
        panic!("the upload is complete");
    };
    assert_eq!((entry.name.as_str(), entry.size), ("a.bin", 1000));
    assert_eq!(fake.drive().contents[&entry.id], content);
    assert_eq!(fake.drive().chunks, 4);
}

#[tokio::test]
async fn a_chunk_refused_for_a_while_is_sent_again() {
    let fake = Fake::start().await;
    let google = fake.google();
    let session = google
        .open(TOKEN, "root", &file("a.bin", 10))
        .await
        .expect("session");
    fake.drive().refusals = vec![(503, "backendError"), (503, "backendError")];
    let sent = google
        .chunk(&session, Bytes::from_static(b"0123456789"), 0, 10)
        .await;
    assert!(matches!(sent, Ok(Step::Done(_))));

    let session = google
        .open(TOKEN, "root", &file("b.bin", 10))
        .await
        .expect("session");
    fake.drive().refusals = vec![(403, "storageQuotaExceeded")];
    let sent = google
        .chunk(&session, Bytes::from_static(b"0123456789"), 0, 10)
        .await;
    assert_eq!(sent, Err(Failure::Full));
}

#[tokio::test]
async fn an_empty_file_is_a_file_too() {
    let fake = Fake::start().await;
    let google = fake.google();
    let session = google
        .open(TOKEN, "root", &file("empty", 0))
        .await
        .expect("session");
    let sent = google.chunk(&session, Bytes::new(), 0, 0).await;
    assert!(matches!(sent, Ok(Step::Done(entry)) if entry.size == 0));
}

#[tokio::test]
async fn the_chunks_go_only_to_the_service() {
    let fake = Fake::start().await;
    let google = fake.google();
    fake.drive().address = "http://elsewhere.example".to_owned();
    assert_eq!(
        google.open(TOKEN, "root", &file("a", 1)).await,
        Err(Failure::Refused)
    );
}
