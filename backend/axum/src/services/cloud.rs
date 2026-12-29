//! Cloud disks, folders on an online service where the NAS keeps copies. They are never mounted,
//! and only the launcher holds the credentials. On with `NAS_CLOUD_MODE=real`. DEVELOPMENT.md
//! describes the connection.

pub mod google;
pub mod vault;

use crate::{
    http::error::ApiFailure,
    services::{
        notifications::{self, Notice, Tone},
        storage::cloud::valid_id,
    },
    utils::{self, now_ms, Mode},
};
use axum::{
    body::{Body, Bytes},
    http::StatusCode,
};
use futures_util::{stream, StreamExt};
use google::{Client, Google, Poll, Step};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use sqlx::SqlitePool;
use std::{
    collections::{HashMap, HashSet},
    future::Future,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::{Duration, Instant},
};
use tokio::sync::OnceCell;
use vault::{Secret, Vault};

const SOURCE: &str = "nas-disk-manager";
const MAX_DISKS: i64 = 8;
const MAX_NAME: usize = 40;
const MAX_FILE_NAME: usize = 255;
/// Longest note an application keeps on a file, within what the service accepts.
const MAX_NOTE: usize = 100;
/// Chunks are multiples of this size, as the service asks.
const CHUNK_UNIT: u64 = 256 * 1024;
const CHUNK: u64 = 32 * CHUNK_UNIT;
/// Under a speed limit, so that the pauses between the chunks stay short.
const SMALLEST_CHUNK: u64 = 4 * CHUNK_UNIT;
/// Time an application or the service has to go on with a content.
const STALLED: Duration = Duration::from_secs(60);
/// Taken off the life of an access token, so none expires on its way.
const EARLY: Duration = Duration::from_secs(120);

/// Why the service or its account did not do what was asked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Failure {
    /// The feature is off on this installation.
    Off,
    UnknownDisk,
    /// The account no longer lets the NAS in and has to be connected again.
    Unauthorized,
    /// The authorization ended before the disk was connected.
    Expired,
    /// The client registered by the owner is wrong or of another type.
    Client,
    /// The project of the owner does not have the service turned on.
    ApiDisabled,
    Missing,
    Full,
    /// The service takes nothing more for now.
    Limit,
    Offline,
    /// The content stopped before the declared size, or changed on its way.
    Incomplete,
    Vault,
    Refused,
}

impl Failure {
    pub fn code(self) -> &'static str {
        match self {
            Self::Off => "cloud_off",
            Self::UnknownDisk => "cloud_unknown_disk",
            Self::Unauthorized => "cloud_unauthorized",
            Self::Expired => "cloud_expired",
            Self::Client => "cloud_client",
            Self::ApiDisabled => "cloud_api_disabled",
            Self::Missing => "cloud_missing",
            Self::Full => "cloud_full",
            Self::Limit => "cloud_limit",
            Self::Offline => "cloud_offline",
            Self::Incomplete => "cloud_incomplete",
            Self::Vault => "cloud_vault",
            Self::Refused => "cloud_refused",
        }
    }
}

impl From<Failure> for ApiFailure {
    fn from(failure: Failure) -> Self {
        let status = match failure {
            Failure::UnknownDisk | Failure::Missing => StatusCode::NOT_FOUND,
            Failure::Unauthorized | Failure::Expired | Failure::Client | Failure::ApiDisabled => {
                StatusCode::CONFLICT
            }
            Failure::Full => StatusCode::INSUFFICIENT_STORAGE,
            Failure::Limit => StatusCode::TOO_MANY_REQUESTS,
            Failure::Incomplete => StatusCode::BAD_REQUEST,
            Failure::Refused => StatusCode::BAD_GATEWAY,
            Failure::Off | Failure::Offline | Failure::Vault => StatusCode::SERVICE_UNAVAILABLE,
        };
        Self(status, failure.code().to_owned())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "kebab-case")]
pub enum CloudProvider {
    GoogleDrive,
}

impl CloudProvider {
    fn id(self) -> &'static str {
        match self {
            Self::GoogleDrive => "google-drive",
        }
    }
}

/// A file or a folder on the service.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Entry {
    pub id: String,
    pub name: String,
    pub folder: bool,
    pub size: u64,
    /// Unix milliseconds.
    pub modified: Option<i64>,
    /// Note an application left with the file.
    pub note: Option<String>,
    #[serde(skip)]
    pub sha256: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Listing {
    pub files: Vec<Entry>,
    /// Asks for the rest of a long folder.
    pub next: Option<String>,
}

/// A file about to be uploaded.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewFile {
    /// Folder that takes it, the one of the disk when missing.
    #[serde(default)]
    pub parent: Option<String>,
    pub name: String,
    pub size: u64,
    /// Unix milliseconds.
    #[serde(default)]
    pub modified: Option<i64>,
    #[serde(default)]
    pub note: Option<String>,
    /// File whose content is replaced, which keeps its place.
    #[serde(default)]
    pub replace: Option<String>,
}

/// The account of a disk and its room.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, utoipa::ToSchema)]
pub struct Usage {
    pub account: String,
    pub used: u64,
    /// Missing for an account without a limit.
    pub total: Option<u64>,
}

/// A cloud disk as the applications see it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct CloudDisk {
    pub id: String,
    pub name: String,
    pub provider: CloudProvider,
    /// False once the account no longer lets the NAS in.
    pub connected: bool,
    /// Longest upload speed in KiB a second.
    pub upload_limit: Option<i64>,
}

/// An authorization under way, with the code the person types on the page of the service.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct CloudPending {
    /// The disk being connected again, missing for a new one.
    pub id: Option<String>,
    pub name: String,
    pub code: String,
    pub address: String,
    /// Unix milliseconds.
    pub expires_at: i64,
    /// The account let the NAS in, and the new disk waits for the name of its folder.
    pub authorized: bool,
    /// Why it stopped, `cloud_denied`, `cloud_expired` or the code of a failure.
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, utoipa::ToSchema)]
pub struct CloudDisks {
    /// Whether this installation connects cloud disks at all.
    pub available: bool,
    pub disks: Vec<CloudDisk>,
    pub pending: Option<CloudPending>,
}

/// What the disk manager asks.
#[derive(Clone, Deserialize, utoipa::ToSchema)]
#[serde(tag = "op", rename_all = "camelCase", deny_unknown_fields)]
pub enum CloudRequest {
    /// Starts the connection of a new disk with the client the owner registered. Without a name the
    /// folder is made afterwards, with `cloudFolder`.
    #[serde(rename_all = "camelCase")]
    CloudConnect {
        #[serde(default)]
        name: Option<String>,
        provider: CloudProvider,
        client_id: String,
        client_secret: String,
    },
    /// Asks for the access to a known disk again, with a new client or the one it has.
    #[serde(rename_all = "camelCase")]
    CloudReconnect {
        id: String,
        #[serde(default)]
        client_id: Option<String>,
        #[serde(default)]
        client_secret: Option<String>,
    },
    /// Makes the folder of the disk just authorized, which completes its connection.
    CloudFolder { name: String },
    /// Gives up the authorization under way.
    CloudCancel {},
    #[serde(rename_all = "camelCase")]
    CloudChange {
        id: String,
        name: String,
        #[serde(default)]
        upload_limit: Option<i64>,
    },
    /// Withdraws the access and forgets the disk, moving its files to the trash of the service
    /// only when asked.
    #[serde(rename_all = "camelCase")]
    CloudForget { id: String, trash_files: bool },
}

impl CloudRequest {
    pub fn carries_secret(&self) -> bool {
        match self {
            Self::CloudConnect { .. } => true,
            Self::CloudReconnect { client_secret, .. } => client_secret.is_some(),
            _ => false,
        }
    }
}

#[derive(Debug, Clone, sqlx::FromRow)]
struct Known {
    id: String,
    name: String,
    folder: String,
    upload_limit: Option<i64>,
}

/// The folder `kept` while it is still there, or else the one named after the disk.
async fn own_folder(
    google: &Google,
    token: &str,
    kept: Option<String>,
    name: &str,
) -> Result<String, Failure> {
    if let Some(kept) = kept {
        if google.has_folder(token, &kept).await? {
            return Ok(kept);
        }
    }
    Ok(google.folder(token, "root", name).await?.id)
}

struct Access {
    token: String,
    until: Instant,
}

struct Pending {
    number: u64,
    view: CloudPending,
    /// Credentials of an authorized disk that has no folder yet, kept in memory only.
    granted: Option<Secret>,
}

#[derive(Default)]
struct Shared {
    google: OnceCell<Google>,
    /// Credentials saved since the launcher started, `None` for those removed.
    secrets: Mutex<HashMap<String, Option<Secret>>>,
    access: tokio::sync::Mutex<HashMap<String, Access>>,
    pending: Mutex<Option<Pending>>,
    /// One folder is made at a time, so a request sent twice makes one disk.
    completing: tokio::sync::Mutex<()>,
    lost: Mutex<HashSet<String>>,
}

#[derive(Clone)]
pub struct Cloud {
    db: SqlitePool,
    enabled: bool,
    vault: Vault,
    shared: Arc<Shared>,
}

fn locked<T>(value: &Mutex<T>) -> MutexGuard<'_, T> {
    value.lock().unwrap_or_else(PoisonError::into_inner)
}

/// An address of the service, which only a development copy may move to a local one.
fn service(variable: &str, address: &str) -> String {
    std::env::var(variable)
        .ok()
        .filter(|_| cfg!(debug_assertions))
        .unwrap_or_else(|| address.to_owned())
}

fn google_drive() -> Result<Google, Failure> {
    let http = reqwest::Client::builder()
        .user_agent(concat!("nas-os/", env!("CARGO_PKG_VERSION")))
        .https_only(!cfg!(debug_assertions))
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(15))
        .build()
        .map_err(|error| {
            eprintln!("cannot build the client of the cloud disks: {error}");
            Failure::Offline
        })?;
    Ok(Google {
        http,
        accounts: service("NAS_GOOGLE_ACCOUNTS", "https://oauth2.googleapis.com"),
        api: service("NAS_GOOGLE_API", "https://www.googleapis.com"),
        pause: Duration::from_secs(1),
    })
}

fn plain(text: &str, longest: usize) -> bool {
    (1..=longest).contains(&text.chars().count())
        && text.trim() == text
        && !text.chars().any(char::is_control)
}

/// Accepts only letters, digits and a few signs.
fn token_like(text: &str, longest: usize) -> bool {
    (1..=longest).contains(&text.len())
        && text
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))
}

pub fn valid_entry(id: &str) -> bool {
    token_like(id, 128) && !id.contains('.')
}

fn valid_file_name(name: &str) -> bool {
    (1..=MAX_FILE_NAME).contains(&name.len())
        && !name.contains(['/', '\0'])
        && !matches!(name, "." | "..")
}

fn disk_name(name: &str) -> Result<(), ApiFailure> {
    if plain(name, MAX_NAME) && valid_file_name(name) {
        Ok(())
    } else {
        Err(ApiFailure::bad("cloud_name"))
    }
}

fn validate(request: &CloudRequest) -> Result<(), ApiFailure> {
    let client = |id: &str, secret: &str| {
        if token_like(id, 200) && token_like(secret, 200) {
            Ok(())
        } else {
            Err(ApiFailure::bad("cloud_client"))
        }
    };
    let (CloudRequest::CloudReconnect { id, .. }
    | CloudRequest::CloudChange { id, .. }
    | CloudRequest::CloudForget { id, .. }) = request
    else {
        return match request {
            CloudRequest::CloudConnect {
                name,
                client_id,
                client_secret,
                ..
            } => {
                name.as_deref().map_or(Ok(()), disk_name)?;
                client(client_id, client_secret)
            }
            CloudRequest::CloudFolder { name } => disk_name(name),
            _ => Ok(()),
        };
    };
    if !valid_id(id) {
        return Err(Failure::UnknownDisk.into());
    }
    match request {
        CloudRequest::CloudReconnect {
            client_id,
            client_secret,
            ..
        } => match (client_id, client_secret) {
            (None, None) => Ok(()),
            (Some(id), Some(secret)) => client(id, secret),
            _ => Err(ApiFailure::bad("cloud_client")),
        },
        CloudRequest::CloudChange {
            name, upload_limit, ..
        } => {
            disk_name(name)?;
            if upload_limit.is_some_and(|limit| !(1..=10_000_000).contains(&limit)) {
                Err(ApiFailure::bad("invalid upload limit"))
            } else {
                Ok(())
            }
        }
        _ => Ok(()),
    }
}

/// Size of the chunks, about four seconds of a speed limit.
fn chunk_size(limit: Option<i64>) -> u64 {
    limit.map_or(CHUNK, |limit| {
        let four_seconds = limit.unsigned_abs().saturating_mul(4 * 1024);
        four_seconds.clamp(SMALLEST_CHUNK, CHUNK) / CHUNK_UNIT * CHUNK_UNIT
    })
}

impl Cloud {
    pub fn new(db: SqlitePool) -> Self {
        Self {
            db,
            enabled: utils::is_real(Mode::Cloud),
            vault: Vault::of_installation(),
            shared: Arc::default(),
        }
    }

    async fn google(&self) -> Result<&Google, Failure> {
        self.shared
            .google
            .get_or_try_init(|| async { google_drive() })
            .await
    }

    fn on(&self) -> Result<(), Failure> {
        if self.enabled {
            Ok(())
        } else {
            Err(Failure::Off)
        }
    }

    async fn rows(&self) -> Result<Vec<Known>, ApiFailure> {
        sqlx::query_as(
            "SELECT id, name, folder, upload_limit FROM cloud_disks ORDER BY created_at, id",
        )
        .fetch_all(&self.db)
        .await
        .map_err(|_| ApiFailure::unavailable("cloud disks unavailable"))
    }

    async fn known(&self, id: &str) -> Result<Known, Failure> {
        self.on()?;
        sqlx::query_as("SELECT id, name, folder, upload_limit FROM cloud_disks WHERE id = ?")
            .bind(id)
            .fetch_optional(&self.db)
            .await
            .map_err(|_| Failure::Vault)?
            .ok_or(Failure::UnknownDisk)
    }

    async fn secret(&self, id: &str) -> Option<Secret> {
        if let Some(saved) = locked(&self.shared.secrets).get(id) {
            return saved.clone();
        }
        self.vault.read(id).await
    }

    pub async fn list(&self) -> Result<CloudDisks, ApiFailure> {
        let mut disks = Vec::new();
        if self.enabled {
            for known in self.rows().await? {
                let lost = locked(&self.shared.lost).contains(&known.id);
                disks.push(CloudDisk {
                    connected: !lost && self.secret(&known.id).await.is_some(),
                    id: known.id,
                    name: known.name,
                    provider: CloudProvider::GoogleDrive,
                    upload_limit: known.upload_limit,
                });
            }
        }
        Ok(CloudDisks {
            available: self.enabled,
            disks,
            pending: locked(&self.shared.pending)
                .as_ref()
                .map(|pending| pending.view.clone()),
        })
    }

    pub async fn request(&self, request: CloudRequest) -> Result<CloudDisks, ApiFailure> {
        self.on()?;
        validate(&request)?;
        match request {
            CloudRequest::CloudConnect {
                name,
                client_id,
                client_secret,
                provider: CloudProvider::GoogleDrive,
            } => {
                self.room_for(name.as_deref()).await?;
                self.authorize(None, name, client_id, client_secret).await?;
            }
            CloudRequest::CloudReconnect {
                id,
                client_id,
                client_secret,
            } => {
                let known = self.known(&id).await?;
                let (client_id, client_secret) = match (client_id, client_secret) {
                    (Some(id), Some(secret)) => (id, secret),
                    _ => {
                        let secret = self.secret(&id).await.ok_or(Failure::Client)?;
                        (secret.client_id, secret.client_secret)
                    }
                };
                self.authorize(Some(id), Some(known.name), client_id, client_secret)
                    .await?;
            }
            CloudRequest::CloudFolder { name } => {
                self.room_for(Some(&name)).await?;
                self.complete(&name).await?;
            }
            CloudRequest::CloudCancel {} => {
                let left = locked(&self.shared.pending).take();
                if let Some(secret) = left.and_then(|pending| pending.granted) {
                    self.withdraw(&secret, None).await?;
                }
            }
            CloudRequest::CloudChange {
                id,
                name,
                upload_limit,
            } => {
                self.known(&id).await?;
                sqlx::query("UPDATE cloud_disks SET name = ?, upload_limit = ? WHERE id = ?")
                    .bind(name)
                    .bind(upload_limit)
                    .bind(id)
                    .execute(&self.db)
                    .await
                    .map_err(|error| match error.as_database_error() {
                        Some(known) if known.is_unique_violation() => {
                            ApiFailure::bad("cloud_name_taken")
                        }
                        _ => ApiFailure::unavailable("cloud disks unavailable"),
                    })?;
            }
            CloudRequest::CloudForget { id, trash_files } => self.forget(&id, trash_files).await?,
        }
        self.list().await
    }

    async fn room_for(&self, name: Option<&str>) -> Result<(), ApiFailure> {
        let known = self.rows().await?;
        if known.len() as i64 >= MAX_DISKS {
            return Err(ApiFailure::bad("cloud_too_many"));
        }
        if known.iter().any(|disk| Some(disk.name.as_str()) == name) {
            return Err(ApiFailure::bad("cloud_name_taken"));
        }
        Ok(())
    }

    /// Makes the folder with an access of its own, since the person may take longer to name it than
    /// the first one lasts. A failure leaves the disk waiting, so the name can be sent again.
    async fn complete(&self, name: &str) -> Result<(), Failure> {
        let _one = self.shared.completing.lock().await;
        let (number, secret) = locked(&self.shared.pending)
            .as_ref()
            .and_then(|pending| Some((pending.number, pending.granted.clone()?)))
            .ok_or(Failure::Expired)?;
        let client = Client {
            id: &secret.client_id,
            secret: &secret.client_secret,
        };
        let tokens = self
            .google()
            .await?
            .refresh(client, &secret.refresh_token)
            .await?;
        self.settle(None, name, secret, &tokens).await?;
        let mut pending = locked(&self.shared.pending);
        if pending.as_ref().is_some_and(|now| now.number == number) {
            *pending = None;
        }
        Ok(())
    }

    async fn authorize(
        &self,
        id: Option<String>,
        name: Option<String>,
        client_id: String,
        client_secret: String,
    ) -> Result<(), Failure> {
        let google = self.google().await?;
        let device = google
            .device(Client {
                id: &client_id,
                secret: &client_secret,
            })
            .await?;
        let number = {
            let mut pending = locked(&self.shared.pending);
            let number = pending.as_ref().map_or(1, |pending| pending.number + 1);
            *pending = Some(Pending {
                number,
                view: CloudPending {
                    id: id.clone(),
                    name: name.clone().unwrap_or_default(),
                    code: device.user_code.clone(),
                    address: device.verification_url.clone(),
                    expires_at: now_ms() + (device.expires_in.min(3600) * 1000) as i64,
                    authorized: false,
                    error: None,
                },
                granted: None,
            });
            number
        };
        let secret = Secret {
            client_id,
            client_secret,
            refresh_token: String::new(),
        };
        let cloud = self.clone();
        tokio::spawn(async move {
            let outcome = cloud.follow(number, id, name, secret, &device).await;
            let mut pending = locked(&cloud.shared.pending);
            if pending.as_ref().is_some_and(|now| now.number == number) {
                match outcome {
                    Ok(None) => *pending = None,
                    Ok(Some(secret)) => {
                        if let Some(pending) = pending.as_mut() {
                            pending.view.authorized = true;
                            pending.granted = Some(secret);
                        }
                    }
                    Err(code) => {
                        if let Some(pending) = pending.as_mut() {
                            pending.view.error = Some(code.to_owned());
                        }
                    }
                }
            }
        });
        Ok(())
    }

    fn dropped(&self, number: u64) -> bool {
        locked(&self.shared.pending)
            .as_ref()
            .is_none_or(|pending| pending.number != number)
    }

    /// Waits for the person. Gives back the credentials when the disk still needs a folder.
    async fn follow(
        &self,
        number: u64,
        id: Option<String>,
        name: Option<String>,
        mut secret: Secret,
        device: &google::Device,
    ) -> Result<Option<Secret>, &'static str> {
        let google = self.google().await.map_err(Failure::code)?;
        let until = Instant::now() + Duration::from_secs(device.expires_in.min(3600));
        let mut interval = Duration::from_secs(device.interval);
        let tokens = loop {
            tokio::time::sleep(interval).await;
            if self.dropped(number) {
                return Ok(None);
            }
            if Instant::now() >= until {
                return Err(Failure::Expired.code());
            }
            let client = Client {
                id: &secret.client_id,
                secret: &secret.client_secret,
            };
            match google.poll(client, &device.device_code).await {
                Ok(Poll::Granted(tokens)) => break tokens,
                Ok(Poll::Denied) => return Err("cloud_denied"),
                Ok(Poll::Expired) => return Err(Failure::Expired.code()),
                Ok(Poll::Slower) => interval += Duration::from_secs(5),
                Ok(Poll::Waiting) | Err(Failure::Offline) => {}
                Err(failure) => return Err(failure.code()),
            }
        };
        if self.dropped(number) {
            return Ok(None);
        }
        secret.refresh_token = tokens
            .refresh_token
            .clone()
            .ok_or(Failure::Unauthorized.code())?;
        let Some(name) = name else {
            return Ok(Some(secret));
        };
        self.settle(id, &name, secret, &tokens)
            .await
            .map(|()| None)
            .map_err(Failure::code)
    }

    async fn settle(
        &self,
        id: Option<String>,
        name: &str,
        secret: Secret,
        tokens: &google::Tokens,
    ) -> Result<(), Failure> {
        let google = self.google().await?;
        let kept = match &id {
            Some(id) => Some(self.known(id).await?.folder),
            None => None,
        };
        let folder = own_folder(google, &tokens.access_token, kept, name).await?;
        let id = match id {
            Some(id) => id,
            None => sqlx::query_scalar("SELECT 'c-' || lower(hex(randomblob(6)))")
                .fetch_one(&self.db)
                .await
                .map_err(|_| Failure::Vault)?,
        };
        self.vault.keep(&id, &secret).await?;
        let saved = sqlx::query(
            "INSERT INTO cloud_disks (id, name, provider, folder, created_at)
             VALUES (?, ?, ?, ?, ?)
             ON CONFLICT (id) DO UPDATE SET folder = excluded.folder",
        )
        .bind(&id)
        .bind(name)
        .bind(CloudProvider::GoogleDrive.id())
        .bind(folder)
        .bind(now_ms())
        .execute(&self.db)
        .await;
        if saved.is_err() {
            let _ = self.vault.forget(&id).await;
            return Err(Failure::Vault);
        }
        locked(&self.shared.secrets).insert(id.clone(), Some(secret));
        locked(&self.shared.lost).remove(&id);
        self.shared.access.lock().await.remove(&id);
        Ok(())
    }

    /// Withdraws an access unless a disk other than `leaving` uses the same client, since Google
    /// withdraws it for all.
    async fn withdraw(&self, secret: &Secret, leaving: Option<&str>) -> Result<(), ApiFailure> {
        for other in self.rows().await? {
            if Some(other.id.as_str()) != leaving
                && self
                    .secret(&other.id)
                    .await
                    .is_some_and(|other| other.client_id == secret.client_id)
            {
                return Ok(());
            }
        }
        let _ = self.google().await?.revoke(&secret.refresh_token).await;
        Ok(())
    }

    /// Its files go first, while the access still works, and a failure there keeps the disk.
    async fn forget(&self, id: &str, trash_files: bool) -> Result<(), ApiFailure> {
        let known = self.known(id).await?;
        if trash_files {
            match self
                .authorized(id, |google, token| {
                    let folder = known.folder.clone();
                    async move { google.trash(&token, &folder).await }
                })
                .await
            {
                Ok(()) | Err(Failure::Missing) => {}
                Err(failure) => return Err(failure.into()),
            }
        }
        if let Some(secret) = self.secret(id).await {
            self.withdraw(&secret, Some(id)).await?;
        }
        self.vault.forget(id).await?;
        sqlx::query("DELETE FROM cloud_disks WHERE id = ?")
            .bind(id)
            .execute(&self.db)
            .await
            .map_err(|_| ApiFailure::unavailable("cloud disks unavailable"))?;
        locked(&self.shared.secrets).insert(id.to_owned(), None);
        locked(&self.shared.lost).remove(id);
        self.shared.access.lock().await.remove(id);
        Ok(())
    }

    /// Marks a disk the account closed out, and says so once.
    async fn lose(&self, id: &str) {
        if !locked(&self.shared.lost).insert(id.to_owned()) {
            return;
        }
        let Ok(known) = self.known(id).await else {
            return;
        };
        notifications::record(
            &self.db,
            SOURCE,
            Tone::Warning,
            Notice::new(
                "cloudDiskUnauthorized",
                "Cloud disk to connect again",
                format!(
                    "Access authorisation for {} expired or revoked. The disk can be connected again in the Disks app.",
                    known.name
                ),
            )
            .with("name", known.name.clone()),
        )
        .await;
    }

    /// The access token of a disk, renewed by one request at a time.
    async fn token(&self, id: &str) -> Result<String, Failure> {
        let mut access = self.shared.access.lock().await;
        if let Some(valid) = access.get(id).filter(|valid| valid.until > Instant::now()) {
            return Ok(valid.token.clone());
        }
        let secret = self.secret(id).await.ok_or(Failure::Unauthorized)?;
        let client = Client {
            id: &secret.client_id,
            secret: &secret.client_secret,
        };
        let tokens = self
            .google()
            .await?
            .refresh(client, &secret.refresh_token)
            .await?;
        let life = Duration::from_secs(tokens.expires_in).saturating_sub(EARLY);
        access.insert(
            id.to_owned(),
            Access {
                token: tokens.access_token.clone(),
                until: Instant::now() + life,
            },
        );
        Ok(tokens.access_token)
    }

    /// Works on the account of a disk. A token refused early is renewed once.
    async fn authorized<T, F, W>(&self, id: &str, work: F) -> Result<T, Failure>
    where
        F: Fn(Google, String) -> W,
        W: Future<Output = Result<T, Failure>>,
    {
        let google = self.google().await?.clone();
        let mut outcome = Err(Failure::Unauthorized);
        for _ in 0..2 {
            outcome = match self.token(id).await {
                Ok(token) => work(google.clone(), token).await,
                Err(failure) => Err(failure),
            };
            if !matches!(outcome, Err(Failure::Unauthorized)) {
                return outcome;
            }
            self.shared.access.lock().await.remove(id);
        }
        self.lose(id).await;
        outcome
    }

    pub async fn usage(&self, id: &str) -> Result<Usage, Failure> {
        self.known(id).await?;
        self.authorized(
            id,
            |google, token| async move { google.usage(&token).await },
        )
        .await
    }

    pub async fn files(
        &self,
        id: &str,
        folder: Option<&str>,
        page: Option<&str>,
    ) -> Result<Listing, Failure> {
        let known = self.known(id).await?;
        let folder = folder.unwrap_or(&known.folder);
        self.authorized(id, |google, token| async move {
            google.list(&token, folder, page).await
        })
        .await
    }

    /// Made again when the owner moved it to the trash, where new files would end up too.
    async fn top(&self, known: &Known) -> Result<String, Failure> {
        let folder = self
            .authorized(&known.id, |google, token| async move {
                own_folder(&google, &token, Some(known.folder.clone()), &known.name).await
            })
            .await?;
        if folder != known.folder {
            sqlx::query("UPDATE cloud_disks SET folder = ? WHERE id = ?")
                .bind(&folder)
                .bind(&known.id)
                .execute(&self.db)
                .await
                .map_err(|_| Failure::Vault)?;
        }
        Ok(folder)
    }

    pub async fn folder(
        &self,
        id: &str,
        parent: Option<&str>,
        name: &str,
    ) -> Result<Entry, Failure> {
        let known = self.known(id).await?;
        if !valid_file_name(name) {
            return Err(Failure::Refused);
        }
        let parent = match parent {
            Some(parent) => parent.to_owned(),
            None => self.top(&known).await?,
        };
        let parent = &parent;
        self.authorized(id, |google, token| async move {
            google.folder(&token, parent, name).await
        })
        .await
    }

    /// Moves a file or a folder to the trash of the service, never the folder of the disk itself.
    pub async fn trash(&self, id: &str, entry: &str) -> Result<(), Failure> {
        let known = self.known(id).await?;
        if entry == known.folder {
            return Err(Failure::Refused);
        }
        self.authorized(id, |google, token| async move {
            google.trash(&token, entry).await
        })
        .await
    }

    pub async fn download(&self, id: &str, entry: &str) -> Result<(Body, Option<u64>), Failure> {
        self.known(id).await?;
        let response = self
            .authorized(id, |google, token| async move {
                google.download(&token, entry).await
            })
            .await?;
        let size = response.content_length();
        let content = stream::unfold(Some(response), |response| async {
            let mut response = response?;
            let read = tokio::time::timeout(STALLED, response.chunk()).await;
            match read {
                Ok(Ok(Some(bytes))) => Some((Ok(bytes), Some(response))),
                Ok(Ok(None)) => None,
                Ok(Err(error)) => Some((Err(std::io::Error::other(error.without_url())), None)),
                Err(_) => Some((Err(std::io::ErrorKind::TimedOut.into()), None)),
            }
        });
        Ok((Body::from_stream(content), size))
    }

    /// Keeps one chunk in memory at a time. A content of another length than declared never becomes
    /// a file, and what the service kept is compared with what was sent.
    pub async fn upload(&self, id: &str, file: NewFile, content: Body) -> Result<Entry, Failure> {
        let known = self.known(id).await?;
        if !valid_file_name(&file.name)
            || file.note.as_ref().is_some_and(|note| note.len() > MAX_NOTE)
        {
            return Err(Failure::Refused);
        }
        let parent = file.parent.as_deref().unwrap_or(&known.folder);
        let session = self
            .authorized(id, |google, token| {
                let file = &file;
                async move { google.open(&token, parent, file).await }
            })
            .await?;
        let google = self.google().await?;
        let size = usize::try_from(chunk_size(known.upload_limit)).unwrap_or(usize::MAX);
        let mut content = content.into_data_stream();
        let (mut hasher, mut waiting) = (Sha256::new(), Vec::new());
        let (mut sent, mut ended) = (0_u64, false);
        let started = Instant::now();
        let done = loop {
            // The last chunk leaves only once the content ended at the declared size.
            if !ended && waiting.len() <= size {
                let read = tokio::time::timeout(STALLED, content.next())
                    .await
                    .map_err(|_| Failure::Incomplete)?;
                ended = read.is_none();
                if let Some(bytes) = read {
                    let bytes = bytes.map_err(|_| Failure::Incomplete)?;
                    hasher.update(&bytes);
                    waiting.extend_from_slice(&bytes);
                }
                let received = sent + waiting.len() as u64;
                if received > file.size || (ended && received < file.size) {
                    return Err(Failure::Incomplete);
                }
                continue;
            }
            let rest = waiting.split_off(size.min(waiting.len()));
            let last = ended && rest.is_empty();
            let chunk = Bytes::from(std::mem::replace(&mut waiting, rest));
            let length = chunk.len() as u64;
            let step = google.chunk(&session, chunk, sent, file.size).await?;
            sent += length;
            match step {
                Step::Done(entry) if last => break entry,
                Step::More if !last => {}
                _ => return Err(Failure::Incomplete),
            }
            if let Some(limit) = known.upload_limit {
                let due = Duration::from_secs_f64(sent as f64 / (limit as f64 * 1024.0));
                tokio::time::sleep(due.saturating_sub(started.elapsed())).await;
            }
        };
        let digest: String = hasher
            .finalize()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        if done.sha256.as_deref().is_some_and(|kept| kept != digest) {
            eprintln!("a file on {id} differs from what was sent");
            if file.replace.is_none() {
                let _ = self.trash(id, &done.id).await;
            }
            return Err(Failure::Incomplete);
        }
        Ok(done)
    }
}

#[cfg(test)]
#[path = "../../tests/services/cloud/fake.rs"]
pub(crate) mod fake;

#[cfg(test)]
#[path = "../../tests/services/cloud.rs"]
mod tests;
