use super::{fake::Fake, *};
use axum::body::to_bytes;
use std::path::PathBuf;

fn folder(name: &str) -> PathBuf {
    let folder = std::env::temp_dir().join(format!("nas-cloud-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    folder
}

fn connect(name: &str) -> CloudRequest {
    CloudRequest::CloudConnect {
        name: Some(name.to_owned()),
        provider: CloudProvider::GoogleDrive,
        client_id: "client.apps".to_owned(),
        client_secret: "client-secret".to_owned(),
    }
}

/// The connection that names its folder only once the account let the NAS in.
fn sign_in() -> CloudRequest {
    CloudRequest::CloudConnect {
        name: None,
        provider: CloudProvider::GoogleDrive,
        client_id: "client.apps".to_owned(),
        client_secret: "client-secret".to_owned(),
    }
}

fn make_folder(name: &str) -> CloudRequest {
    CloudRequest::CloudFolder {
        name: name.to_owned(),
    }
}

async fn settled(cloud: &Cloud) -> CloudDisks {
    for _ in 0..500 {
        let disks = cloud.list().await.expect("disks");
        if disks
            .pending
            .as_ref()
            .is_none_or(|pending| pending.authorized || pending.error.is_some())
        {
            return disks;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    panic!("the authorization never ended");
}

async fn connected(name: &str) -> (Fake, Cloud, String, PathBuf) {
    let (fake, folder) = (Fake::start().await, folder(name));
    let cloud = fake.cloud(folder.clone()).await;
    cloud.request(connect("Drive")).await.expect("started");
    let disks = settled(&cloud).await;
    assert_eq!(disks.pending, None);
    let id = disks.disks[0].id.clone();
    (fake, cloud, id, folder)
}

fn file(name: &str, size: usize) -> NewFile {
    NewFile {
        parent: None,
        name: name.to_owned(),
        size: size as u64,
        modified: Some(1_798_194_030_123),
        note: Some("note".to_owned()),
        replace: None,
    }
}

fn code(result: Result<CloudDisks, ApiFailure>) -> String {
    result.expect_err("refused").1
}

#[tokio::test]
async fn the_feature_is_off_until_it_is_turned_on() {
    let cloud = Cloud::new(
        crate::services::database::open_in_memory()
            .await
            .expect("db"),
    );
    let disks = cloud.list().await.expect("disks");
    assert!(!disks.available && disks.disks.is_empty());
    assert_eq!(code(cloud.request(connect("Drive")).await), "cloud_off");
    assert_eq!(cloud.usage("c-0123456789ab").await, Err(Failure::Off));
}

#[tokio::test]
async fn a_disk_connects_once_the_code_is_typed() {
    let (fake, folder) = (Fake::start().await, folder("connect"));
    fake.drive().waits = vec!["authorization_pending", "authorization_pending"];
    let cloud = fake.cloud(folder.clone()).await;
    let started = cloud.request(connect("Drive")).await.expect("started");
    let pending = started.pending.expect("pending");
    assert_eq!(pending.code, "ABCD-EFGH");
    assert_eq!(pending.address, "https://www.google.com/device");

    let disks = settled(&cloud).await;
    let disk = &disks.disks[0];
    assert!(disk.connected && valid_id(&disk.id));
    assert_eq!(fake.names(), ["Drive"]);

    let usage = cloud.usage(&disk.id).await.expect("usage");
    assert_eq!((usage.used, usage.total), (250, Some(1000)));

    let told = serde_json::to_string(&disks).expect("json");
    assert!(!told.contains("secret") && !told.contains("refresh"));
    assert_eq!(
        code(cloud.request(connect("Drive")).await),
        "cloud_name_taken"
    );
    std::fs::remove_dir_all(folder).expect("removed");
}

#[tokio::test]
async fn the_credentials_stay_private_and_open_the_disk_after_a_restart() {
    use std::os::unix::fs::PermissionsExt;
    let (_fake, cloud, id, folder) = connected("restart").await;
    let path = folder.join(format!("nas-os.cloud-{id}"));
    let mode = std::fs::metadata(&path).expect("file").permissions().mode();
    assert_eq!(mode & 0o777, 0o600);

    let kept: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM cloud_disks WHERE folder LIKE '%refresh%' OR name LIKE '%refresh%'",
    )
    .fetch_one(&cloud.db)
    .await
    .expect("rows");
    assert_eq!(kept, 0);

    let restarted = Cloud {
        shared: Arc::new(Shared {
            google: OnceCell::new_with(Some(cloud.google().await.expect("google").clone())),
            ..Shared::default()
        }),
        ..cloud
    };
    assert!(restarted.list().await.expect("disks").disks[0].connected);
    assert!(restarted.usage(&id).await.is_ok());
    std::fs::remove_dir_all(folder).expect("removed");
}

#[tokio::test]
async fn the_folder_is_made_after_the_account_lets_the_nas_in() {
    let (fake, folder) = (Fake::start().await, folder("later"));
    let cloud = fake.cloud(folder.clone()).await;
    assert_eq!(
        code(cloud.request(make_folder("Backup")).await),
        "cloud_expired"
    );

    cloud.request(sign_in()).await.expect("started");
    let waiting = settled(&cloud).await;
    let pending = waiting.pending.as_ref().expect("pending");
    assert!(pending.authorized && pending.error.is_none() && pending.name.is_empty());
    assert!(waiting.disks.is_empty() && fake.names().is_empty());
    let told = serde_json::to_string(&waiting).expect("json");
    assert!(!told.contains("secret") && !told.contains("refresh"));

    assert_eq!(code(cloud.request(make_folder("a/b")).await), "cloud_name");
    fake.drive().refusals = vec![(403, "forbidden")];
    assert_eq!(
        code(cloud.request(make_folder("Backup")).await),
        "cloud_refused"
    );
    assert!(cloud.list().await.expect("disks").pending.is_some());

    let (one, two) = tokio::join!(
        cloud.request(make_folder("Backup")),
        cloud.request(make_folder("Backup"))
    );
    assert!(
        one.is_ok() != two.is_ok(),
        "a request sent twice makes one disk"
    );
    let disks = cloud.list().await.expect("disks");
    assert_eq!(disks.pending, None);
    assert_eq!(disks.disks.len(), 1);
    assert_eq!(fake.names(), ["Backup"]);
    assert!(cloud.usage(&disks.disks[0].id).await.is_ok());

    cloud.request(sign_in()).await.expect("started");
    settled(&cloud).await;
    assert_eq!(
        code(cloud.request(make_folder("Backup")).await),
        "cloud_name_taken"
    );
    let cancel = CloudRequest::CloudCancel {};
    cloud.request(cancel).await.expect("given up");
    assert!(fake.drive().revoked.is_empty(), "the other disk uses it");
    std::fs::remove_dir_all(folder).expect("removed");
}

#[tokio::test]
async fn an_access_given_up_before_its_folder_is_withdrawn() {
    let fake = Fake::start().await;
    let cloud = fake.cloud(folder("given-up")).await;
    cloud.request(sign_in()).await.expect("started");
    settled(&cloud).await;
    let left = cloud
        .request(CloudRequest::CloudCancel {})
        .await
        .expect("given up");
    assert_eq!(left.pending, None);
    assert_eq!(fake.drive().revoked, ["refresh"]);
    assert!(fake.names().is_empty());
}

#[tokio::test]
async fn an_authorization_denied_or_expired_says_why() {
    for (reason, expected) in [
        ("access_denied", "cloud_denied"),
        ("expired_token", "cloud_expired"),
        ("unauthorized_client", "cloud_client"),
    ] {
        let fake = Fake::start().await;
        fake.drive().waits = vec![reason];
        let cloud = fake.cloud(folder("denied")).await;
        cloud.request(connect("Drive")).await.expect("started");
        let disks = settled(&cloud).await;
        assert_eq!(
            disks.pending.expect("pending").error.as_deref(),
            Some(expected)
        );
        assert!(disks.disks.is_empty());
        let left = cloud
            .request(CloudRequest::CloudCancel {})
            .await
            .expect("given up");
        assert_eq!(left.pending, None);
    }
}

#[tokio::test]
async fn an_authorization_given_up_connects_nothing() {
    let fake = Fake::start().await;
    fake.drive().waits = vec!["authorization_pending"; 100_000];
    let cloud = fake.cloud(folder("cancel")).await;
    cloud.request(connect("Drive")).await.expect("started");
    cloud
        .request(CloudRequest::CloudCancel {})
        .await
        .expect("given up");
    fake.drive().waits.clear();
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert!(cloud.list().await.expect("disks").disks.is_empty());
}

#[tokio::test]
async fn wrong_requests_are_refused_before_they_leave() {
    let (fake, cloud) = {
        let fake = Fake::start().await;
        let cloud = fake.cloud(folder("wrong")).await;
        (fake, cloud)
    };
    for name in ["", " Drive", "a/b", "..", &"x".repeat(41)] {
        assert_eq!(
            code(cloud.request(connect(name)).await),
            "cloud_name",
            "{name}"
        );
    }
    let with = |client_id: &str, client_secret: &str| CloudRequest::CloudConnect {
        name: Some("Drive".to_owned()),
        provider: CloudProvider::GoogleDrive,
        client_id: client_id.to_owned(),
        client_secret: client_secret.to_owned(),
    };
    for request in [with("", "x"), with("a b", "x"), with("client.apps", "a&b")] {
        assert_eq!(code(cloud.request(request).await), "cloud_client");
    }
    assert_eq!(
        code(cloud.request(with("other.apps", "x")).await),
        "cloud_client"
    );
    for id in ["", "c-1", "n-0123456789ab", "c-0123456789ab"] {
        let forget = CloudRequest::CloudForget {
            id: id.to_owned(),
            trash_files: false,
        };
        assert_eq!(code(cloud.request(forget).await), "cloud_unknown_disk");
    }
    assert!(fake.names().is_empty());
}

#[tokio::test]
async fn an_access_withdrawn_is_told_once_and_can_be_given_again() {
    let (fake, cloud, id, folder) = connected("lost").await;
    fake.drive().refused_refresh = true;
    cloud.shared.access.lock().await.clear();
    for _ in 0..2 {
        assert_eq!(cloud.usage(&id).await, Err(Failure::Unauthorized));
    }
    assert!(!cloud.list().await.expect("disks").disks[0].connected);
    let told: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM notifications WHERE key = 'cloudDiskUnauthorized'",
    )
    .fetch_one(&cloud.db)
    .await
    .expect("notifications");
    assert_eq!(told, 1);

    fake.drive().refused_refresh = false;
    let again = CloudRequest::CloudReconnect {
        id: id.clone(),
        client_id: None,
        client_secret: None,
    };
    cloud.request(again).await.expect("started");
    let disks = settled(&cloud).await;
    assert_eq!(disks.disks.len(), 1);
    assert!(disks.disks[0].connected);
    assert_eq!(fake.names(), ["Drive"], "the folder is the one it had");
    std::fs::remove_dir_all(folder).expect("removed");
}

#[tokio::test]
async fn a_token_refused_early_is_renewed() {
    let (fake, cloud, id, folder) = connected("renew").await;
    cloud.usage(&id).await.expect("usage");
    fake.drive().refreshes += 1;
    cloud.usage(&id).await.expect("usage with a new token");
    assert!(cloud.list().await.expect("disks").disks[0].connected);
    std::fs::remove_dir_all(folder).expect("removed");
}

#[tokio::test]
async fn a_file_goes_up_in_chunks_and_comes_back_the_same() {
    let (fake, cloud, id, folder) = connected("upload").await;
    let limit = CloudRequest::CloudChange {
        id: id.clone(),
        name: "Drive".to_owned(),
        upload_limit: Some(10_000_000),
    };
    cloud.request(limit).await.expect("changed");
    let content: Vec<u8> = (0..CHUNK as usize * 2 + 77)
        .map(|at| (at % 251) as u8)
        .collect();
    let parent = cloud.folder(&id, None, "Foto").await.expect("folder");
    let new = NewFile {
        parent: Some(parent.id.clone()),
        ..file("a.bin", content.len())
    };
    let sent = cloud
        .upload(&id, new, Body::from(content.clone()))
        .await
        .expect("uploaded");
    assert_eq!(sent.size, content.len() as u64);
    assert_eq!(sent.modified, Some(1_798_194_030_123));
    assert_eq!(sent.note.as_deref(), Some("note"));
    assert_eq!(fake.drive().chunks, 3);

    let top = cloud.files(&id, None, None).await.expect("top");
    assert_eq!(top.files, std::slice::from_ref(&parent));
    let inside = cloud
        .files(&id, Some(&parent.id), None)
        .await
        .expect("inside");
    assert_eq!(inside.files[0].id, sent.id);

    let (body, size) = cloud.download(&id, &sent.id).await.expect("content");
    assert_eq!(size, Some(content.len() as u64));
    assert_eq!(to_bytes(body, usize::MAX).await.expect("bytes"), content);
    std::fs::remove_dir_all(folder).expect("removed");
}

#[tokio::test]
async fn a_file_replaced_keeps_its_place() {
    let (fake, cloud, id, folder) = connected("replace").await;
    let first = cloud
        .upload(&id, file("a", 3), Body::from("one"))
        .await
        .expect("first");
    let again = NewFile {
        replace: Some(first.id.clone()),
        ..file("a", 5)
    };
    let second = cloud
        .upload(&id, again, Body::from("again"))
        .await
        .expect("second");
    assert_eq!(first.id, second.id);
    assert_eq!(fake.names(), ["Drive", "a"]);

    let gone = NewFile {
        replace: Some("gone".to_owned()),
        ..file("a", 5)
    };
    let sent = cloud.upload(&id, gone, Body::from("again")).await;
    assert_eq!(sent, Err(Failure::Missing));
    std::fs::remove_dir_all(folder).expect("removed");
}

#[tokio::test]
async fn a_content_of_another_size_or_damaged_never_becomes_a_file() {
    let (fake, cloud, id, folder) = connected("sizes").await;
    for (size, content) in [(5, "four"), (3, "four"), (0, "x")] {
        let sent = cloud
            .upload(&id, file("a", size), Body::from(content))
            .await;
        assert_eq!(sent, Err(Failure::Incomplete), "{size}");
    }
    let mut named = file("a/b", 1);
    assert_eq!(
        cloud.upload(&id, named.clone(), Body::from("x")).await,
        Err(Failure::Refused)
    );
    named = NewFile {
        note: Some("n".repeat(MAX_NOTE + 1)),
        ..file("a", 1)
    };
    assert_eq!(
        cloud.upload(&id, named, Body::from("x")).await,
        Err(Failure::Refused)
    );

    fake.drive().damages = true;
    let sent = cloud.upload(&id, file("a", 4), Body::from("four")).await;
    assert_eq!(sent, Err(Failure::Incomplete));
    assert_eq!(fake.names(), ["Drive"], "the damaged file is in the trash");
    std::fs::remove_dir_all(folder).expect("removed");
}

#[tokio::test]
async fn the_trash_takes_files_but_never_the_folder_of_the_disk() {
    let (fake, cloud, id, folder) = connected("trash").await;
    let root = cloud.known(&id).await.expect("disk").folder;
    let file = fake.add(&root, "a", b"content");
    cloud.trash(&id, &file).await.expect("trashed");
    assert_eq!(fake.names(), ["Drive"]);
    assert_eq!(cloud.trash(&id, &root).await, Err(Failure::Refused));
    assert_eq!(cloud.folder(&id, None, "a/b").await, Err(Failure::Refused));
    std::fs::remove_dir_all(folder).expect("removed");
}

#[tokio::test]
async fn a_folder_of_the_disk_moved_to_the_trash_is_made_again() {
    let (fake, cloud, id, folder) = connected("again").await;
    let before = cloud.known(&id).await.expect("disk").folder;
    for file in &mut fake.drive().files {
        file["trashed"] = serde_json::json!(true);
    }
    cloud.folder(&id, None, "Photos").await.expect("folder");
    let after = cloud.known(&id).await.expect("disk").folder;
    assert_ne!(before, after);
    assert_eq!(fake.names(), ["Drive", "Photos"]);
    cloud.folder(&id, None, "Photos").await.expect("folder");
    assert_eq!(cloud.known(&id).await.expect("disk").folder, after);
    std::fs::remove_dir_all(folder).expect("removed");
}

#[tokio::test]
async fn a_disk_forgotten_withdraws_the_access_and_leaves_the_files() {
    let (fake, cloud, id, folder) = connected("forget").await;
    let forget = CloudRequest::CloudForget {
        id: id.clone(),
        trash_files: false,
    };
    let left = cloud.request(forget).await.expect("forgotten");
    assert!(left.disks.is_empty());
    assert_eq!(fake.drive().revoked, ["refresh"]);
    assert_eq!(fake.names(), ["Drive"]);
    assert!(!folder.join(format!("nas-os.cloud-{id}")).exists());
    assert_eq!(cloud.usage(&id).await, Err(Failure::UnknownDisk));
    std::fs::remove_dir_all(folder).expect("removed");
}

#[tokio::test]
async fn an_access_shared_with_another_disk_is_not_withdrawn() {
    let (fake, cloud, id, folder) = connected("shared").await;
    cloud.request(connect("Second")).await.expect("started");
    assert_eq!(settled(&cloud).await.disks.len(), 2);
    let forget = CloudRequest::CloudForget {
        id,
        trash_files: true,
    };
    let left = cloud.request(forget).await.expect("forgotten");
    assert_eq!(left.disks[0].name, "Second");
    assert!(fake.drive().revoked.is_empty());
    assert_eq!(fake.names(), ["Second"]);
    std::fs::remove_dir_all(folder).expect("removed");
}

#[tokio::test]
async fn a_disk_stays_while_its_files_cannot_go() {
    let (fake, cloud, id, folder) = connected("stays").await;
    fake.drive().refusals = vec![(403, "forbidden")];
    let forget = CloudRequest::CloudForget {
        id: id.clone(),
        trash_files: true,
    };
    assert_eq!(code(cloud.request(forget).await), "cloud_refused");
    assert!(cloud.usage(&id).await.is_ok());
    std::fs::remove_dir_all(folder).expect("removed");
}

#[test]
fn a_speed_limit_makes_the_chunks_smaller() {
    assert_eq!(chunk_size(None), CHUNK);
    assert_eq!(chunk_size(Some(1)), SMALLEST_CHUNK);
    assert_eq!(chunk_size(Some(1_000_000)), CHUNK);
    let some = chunk_size(Some(700));
    assert!(some > SMALLEST_CHUNK && some < CHUNK && some.is_multiple_of(CHUNK_UNIT));
}

#[test]
fn only_the_requests_with_the_secret_of_the_client_need_https() {
    assert!(connect("Drive").carries_secret());
    assert!(!CloudRequest::CloudCancel {}.carries_secret());
    let again = |client_secret: Option<String>| CloudRequest::CloudReconnect {
        id: String::new(),
        client_id: None,
        client_secret,
    };
    assert!(again(Some("x".to_owned())).carries_secret());
    assert!(!again(None).carries_secret());
}
