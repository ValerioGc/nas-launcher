//! Google Drive as the tests need it, on a local port, with its accounts, folders and uploads.

use super::{google::Google, vault::Vault, Cloud, Shared};
use crate::services::database;
use axum::{
    body::Bytes,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, post, put},
    Json, Router,
};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{Arc, Mutex, MutexGuard},
    time::Duration,
};

#[derive(Default)]
pub struct Drive {
    pub address: String,
    pub files: Vec<Value>,
    pub contents: HashMap<String, Vec<u8>>,
    uploads: HashMap<String, (Value, Vec<u8>)>,
    made: usize,
    /// Answers of the accounts before the authorization is granted.
    pub waits: Vec<&'static str>,
    /// Refusals the next requests to Drive meet, first to last.
    pub refusals: Vec<(u16, &'static str)>,
    /// How many of the next chunks lose their second half.
    pub halves: usize,
    pub refused_refresh: bool,
    /// Whether the digests of the uploads are wrong.
    pub damages: bool,
    pub refreshes: usize,
    pub revoked: Vec<String>,
    pub chunks: usize,
}

#[derive(Clone, Default)]
pub struct Fake(pub Arc<Mutex<Drive>>);

type Answer = Result<Json<Value>, Response>;

impl Fake {
    pub fn drive(&self) -> MutexGuard<'_, Drive> {
        self.0.lock().expect("drive")
    }

    /// Starts the service and returns it with its address.
    pub async fn start() -> Self {
        let fake = Self::default();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("port");
        fake.drive().address = format!("http://{}", listener.local_addr().expect("address"));
        let router = Router::new()
            .route("/device/code", post(device))
            .route("/token", post(token))
            .route("/revoke", post(revoke))
            .route("/drive/v3/about", get(about))
            .route("/drive/v3/files", get(search).post(create))
            .route("/drive/v3/files/{id}", get(read).patch(change))
            .route("/upload/drive/v3/files", post(open_new))
            .route(
                "/upload/drive/v3/files/{id}",
                axum::routing::patch(open_again),
            )
            .route("/session/{id}", put(chunk))
            .layer(axum::extract::DefaultBodyLimit::disable())
            .with_state(fake.clone());
        tokio::spawn(async move { axum::serve(listener, router).await });
        fake
    }

    pub fn google(&self) -> Google {
        let address = self.drive().address.clone();
        Google {
            http: reqwest::Client::new(),
            accounts: address.clone(),
            api: address,
            pause: Duration::from_millis(1),
        }
    }

    /// Cloud disks that speak to this service and keep their credentials in `folder`.
    pub async fn cloud(&self, folder: PathBuf) -> Cloud {
        Cloud {
            db: database::open_in_memory().await.expect("database"),
            enabled: true,
            vault: Vault::Folder(folder),
            shared: Arc::new(Shared {
                google: tokio::sync::OnceCell::new_with(Some(self.google())),
                ..Shared::default()
            }),
        }
    }

    pub fn names(&self) -> Vec<String> {
        self.drive()
            .files
            .iter()
            .filter(|file| file["trashed"] == false)
            .map(|file| file["name"].as_str().expect("name").to_owned())
            .collect()
    }

    pub fn add(&self, parent: &str, name: &str, content: &[u8]) -> String {
        let mut drive = self.drive();
        let id = drive.id();
        let about = json!({ "name": name, "parents": [parent] });
        drive.store(&id, &about, content.to_vec());
        id
    }
}

impl Drive {
    fn id(&mut self) -> String {
        self.made += 1;
        format!("file_{}", self.made)
    }

    fn store(&mut self, id: &str, about: &Value, content: Vec<u8>) -> Value {
        let digest: String = Sha256::digest(&content)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        let mut file = self
            .files
            .iter()
            .position(|file| file["id"] == id)
            .map_or_else(
                || json!({ "id": id, "trashed": false }),
                |at| self.files.remove(at),
            );
        for (key, value) in about.as_object().expect("metadata") {
            file[key] = value.clone();
        }
        file["size"] = json!(content.len().to_string());
        file["sha256Checksum"] = json!(if self.damages { "0".to_owned() } else { digest });
        self.contents.insert(id.to_owned(), content);
        self.files.push(file.clone());
        file
    }

    /// The next refusal to give, or one for a token this service did not issue.
    fn check(&mut self, headers: &HeaderMap) -> Result<(), Response> {
        if !self.refusals.is_empty() {
            let (status, reason) = self.refusals.remove(0);
            return Err(refuse(status, reason));
        }
        let known = headers
            .get("authorization")
            .and_then(|value| value.to_str().ok())
            .is_some_and(|value| value == format!("Bearer access-{}", self.refreshes));
        if known {
            Ok(())
        } else {
            Err(refuse(401, "authError"))
        }
    }
}

fn refuse(status: u16, reason: &str) -> Response {
    (
        StatusCode::from_u16(status).expect("status"),
        Json(json!({ "error": { "code": status, "errors": [{ "reason": reason }] } })),
    )
        .into_response()
}

fn form(body: &Bytes) -> HashMap<String, String> {
    url::form_urlencoded::parse(body).into_owned().collect()
}

fn sign_in_refusal(reason: &str) -> Response {
    (StatusCode::BAD_REQUEST, Json(json!({ "error": reason }))).into_response()
}

async fn device(body: Bytes) -> Answer {
    let form = form(&body);
    if form["client_id"] != "client.apps" {
        return Err(sign_in_refusal("invalid_client"));
    }
    assert_eq!(form["scope"], "https://www.googleapis.com/auth/drive.file");
    Ok(Json(json!({
        "device_code": "device",
        "user_code": "ABCD-EFGH",
        "verification_url": "https://www.google.com/device",
        "expires_in": 1800,
        "interval": 0,
    })))
}

async fn token(State(fake): State<Fake>, body: Bytes) -> Answer {
    let form = form(&body);
    assert_eq!(form["client_secret"], "client-secret");
    let mut drive = fake.drive();
    if form["grant_type"] == "refresh_token" {
        if drive.refused_refresh {
            return Err(sign_in_refusal("invalid_grant"));
        }
        assert_eq!(form["refresh_token"], "refresh");
        drive.refreshes += 1;
    } else if !drive.waits.is_empty() {
        let reason = drive.waits.remove(0);
        return Err(sign_in_refusal(reason));
    }
    Ok(Json(json!({
        "access_token": format!("access-{}", drive.refreshes),
        "expires_in": 3600,
        "refresh_token": "refresh",
    })))
}

async fn revoke(State(fake): State<Fake>, body: Bytes) -> Json<Value> {
    fake.drive().revoked.push(form(&body)["token"].clone());
    Json(json!({}))
}

async fn about(State(fake): State<Fake>, headers: HeaderMap) -> Answer {
    fake.drive().check(&headers)?;
    Ok(Json(json!({
        "user": { "emailAddress": "owner@example.com" },
        "storageQuota": { "limit": "1000", "usage": "250" },
    })))
}

async fn search(
    State(fake): State<Fake>,
    headers: HeaderMap,
    Query(query): Query<HashMap<String, String>>,
) -> Answer {
    let mut drive = fake.drive();
    drive.check(&headers)?;
    let wanted = &query["q"];
    let quoted: Vec<&str> = wanted.split('\'').collect();
    let named = wanted.contains("name = ").then(|| quoted[quoted.len() - 2]);
    let files: Vec<&Value> = drive
        .files
        .iter()
        .filter(|file| {
            file["trashed"] == false
                && file["parents"][0] == quoted[1]
                && named.is_none_or(|name| file["name"] == name)
        })
        .collect();
    Ok(Json(json!({ "files": files })))
}

async fn create(
    State(fake): State<Fake>,
    headers: HeaderMap,
    Json(mut about): Json<Value>,
) -> Answer {
    let mut drive = fake.drive();
    drive.check(&headers)?;
    about["id"] = json!(drive.id());
    about["trashed"] = json!(false);
    drive.files.push(about.clone());
    Ok(Json(about))
}

async fn read(
    State(fake): State<Fake>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Query(query): Query<HashMap<String, String>>,
) -> Result<Response, Response> {
    let mut drive = fake.drive();
    drive.check(&headers)?;
    if query.contains_key("alt") {
        return drive
            .contents
            .get(&id)
            .map(|content| content.clone().into_response())
            .ok_or_else(|| refuse(404, "notFound"));
    }
    drive
        .files
        .iter()
        .find(|file| file["id"] == id)
        .map(|file| Json(file.clone()).into_response())
        .ok_or_else(|| refuse(404, "notFound"))
}

async fn change(
    State(fake): State<Fake>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(about): Json<Value>,
) -> Answer {
    let mut drive = fake.drive();
    drive.check(&headers)?;
    let file = drive
        .files
        .iter_mut()
        .find(|file| file["id"] == id)
        .ok_or_else(|| refuse(404, "notFound"))?;
    file["trashed"] = about["trashed"].clone();
    Ok(Json(file.clone()))
}

fn session(drive: &mut Drive, id: String, about: Value) -> Response {
    let address = format!("{}/session/{id}", drive.address);
    drive.uploads.insert(id, (about, Vec::new()));
    [("location", address)].into_response()
}

async fn open_new(
    State(fake): State<Fake>,
    headers: HeaderMap,
    Json(about): Json<Value>,
) -> Result<Response, Response> {
    let mut drive = fake.drive();
    drive.check(&headers)?;
    let id = drive.id();
    Ok(session(&mut drive, id, about))
}

async fn open_again(
    State(fake): State<Fake>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(about): Json<Value>,
) -> Result<Response, Response> {
    let mut drive = fake.drive();
    drive.check(&headers)?;
    if !drive.files.iter().any(|file| file["id"] == id) {
        return Err(refuse(404, "notFound"));
    }
    Ok(session(&mut drive, id, about))
}

async fn chunk(
    State(fake): State<Fake>,
    headers: HeaderMap,
    Path(id): Path<String>,
    body: Bytes,
) -> Result<Response, Response> {
    let mut drive = fake.drive();
    if !drive.refusals.is_empty() {
        let (status, reason) = drive.refusals.remove(0);
        return Err(refuse(status, reason));
    }
    let range = headers["content-range"].to_str().expect("range").to_owned();
    let (place, total) = range
        .strip_prefix("bytes ")
        .and_then(|range| range.split_once('/'))
        .expect("range");
    let total: usize = total.parse().expect("total");
    let (about, mut content) = drive.uploads.remove(&id).expect("upload");
    if place != "*" {
        drive.chunks += 1;
        let from: usize = place
            .split('-')
            .next()
            .expect("from")
            .parse()
            .expect("from");
        assert_eq!(from, content.len(), "a chunk goes on from the last byte");
        let kept = if drive.halves > 0 {
            drive.halves -= 1;
            body.len() / 2
        } else {
            body.len()
        };
        content.extend_from_slice(&body[..kept]);
    }
    if content.len() == total {
        return Ok(Json(drive.store(&id, &about, content)).into_response());
    }
    let held = content.len();
    drive.uploads.insert(id, (about, content));
    if held == 0 {
        return Ok(StatusCode::PERMANENT_REDIRECT.into_response());
    }
    let range = [("range", format!("bytes=0-{}", held - 1))];
    Ok((StatusCode::PERMANENT_REDIRECT, range).into_response())
}
