//! The encryption engine nas-cipher, installed on request from the Security Center.
//!
//! The engine runs as its own service and answers on a unix socket in a folder owned by the
//! launcher. Every change to the machine runs in the root unit `nas-os-cipher@<action>.service`
//! (installation, update, start, stop and removal). The Security Center reaches the engine through
//! the public routes, the applications whose manifest asks for `permissions.cipher` through the app
//! channel. Every operation on files becomes a task of the widget, which can stop it.

use crate::{
    apps::services::nas_system_settings::updates::{self, Component},
    http::{error::ApiFailure, proxy},
    utils::{self, Mode},
    widgets::services::tasks::{self, NewTask, TaskState, TaskUpdate},
};
use axum::{
    body::Bytes,
    http::{header, HeaderValue, Method, Request, StatusCode},
    response::{IntoResponse, Response},
};
use http_body_util::{BodyExt, Full};
use hyper_util::rt::TokioIo;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::SqlitePool;
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::LazyLock,
    time::{Duration, SystemTime},
};
use tokio::sync::Mutex;

const APP: &str = "nas-security-center";
const SERVICE: &str = "nas-cipher.service";
const INSTALL_TASK: &str = "cipher-install";
const EXCHANGE_TIMEOUT: Duration = Duration::from_secs(120);
const ACTION_TIMEOUT: Duration = Duration::from_secs(15 * 60);
const QUERY_TIMEOUT: Duration = Duration::from_secs(5);
const WATCH_INTERVAL: Duration = Duration::from_millis(500);
/// How long the engine keeps the report of a finished operation.
const REPORT_KEPT_FOR: Duration = Duration::from_secs(60 * 60);
/// Reports in a row the engine may fail to give before its operation counts as lost.
const MISSED_REPORTS: u32 = 3;
const MAX_SECRET: usize = 1024;
const MAX_RULE: usize = 32;
const MAX_KEY_NAME: usize = 64;
const MAX_INSPECTED: usize = 1000;
const MAX_PATH: usize = 4096;

static OPERATION: LazyLock<Mutex<Operation>> = LazyLock::new(|| Mutex::new(Operation::default()));
/// The application that started each operation of the engine, which alone may follow or stop it.
static OWNERS: LazyLock<std::sync::Mutex<HashMap<u64, String>>> =
    LazyLock::new(|| std::sync::Mutex::new(HashMap::new()));

/// The engine as the Security Center shows it.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    /// Whether this installation may change the machine
    pub available: bool,
    pub installed: bool,
    pub version: Option<String>,
    /// Started at every boot
    pub enabled: bool,
    /// Answering on its socket
    pub running: bool,
    /// The default key and the recovery key exist
    pub active: bool,
    /// Fingerprint of the recovery key
    pub recovery: Option<String>,
    pub operation: Operation,
}

/// The change to the machine in progress, or the reason the last one failed.
#[derive(Debug, Clone, Default, Serialize, utoipa::ToSchema)]
pub struct Operation {
    pub phase: String,
    pub error: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
struct EngineStatus {
    #[serde(default)]
    active: bool,
    recovery: Option<String>,
}

#[derive(Debug, Deserialize, utoipa::ToSchema)]
#[serde(deny_unknown_fields)]
pub struct Toggle {
    pub enabled: bool,
}

#[derive(Debug, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(deny_unknown_fields)]
pub struct PasswordRequest {
    pub password: String,
}

#[derive(Debug, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(deny_unknown_fields)]
pub struct WordsRequest {
    pub words: String,
}

#[derive(Debug, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(deny_unknown_fields)]
pub struct PasswordChange {
    pub current: String,
    pub new: String,
}

/// The key of a rule, with the application it belongs to when that one is installed.
#[derive(Debug, Serialize, Deserialize, PartialEq, Eq, utoipa::ToSchema)]
pub struct RuleKey {
    pub key: String,
    /// Id of the installed application whose rule it is
    pub app: Option<String>,
    /// Name of that application
    pub name: Option<String>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InspectRequest {
    pub paths: Vec<String>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PreviewRequest {
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub password: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub words: Option<String>,
    #[serde(default)]
    pub remember: bool,
}

/// What the engine answered, passed on as it is.
#[derive(Debug)]
pub struct Answer {
    pub status: StatusCode,
    pub kind: Option<HeaderValue>,
    pub body: Bytes,
}

impl IntoResponse for Answer {
    fn into_response(self) -> Response {
        let mut response = (self.status, self.body).into_response();
        match self.kind {
            Some(kind) => {
                response.headers_mut().insert(header::CONTENT_TYPE, kind);
            }
            None => {
                response.headers_mut().remove(header::CONTENT_TYPE);
            }
        }
        response
    }
}

/// A report of the engine on one operation, the part the launcher reads.
#[derive(Debug, Deserialize)]
struct Report {
    id: u64,
    action: String,
    state: String,
    files_total: usize,
    files_done: usize,
    bytes_total: u64,
    bytes_done: u64,
    #[serde(default)]
    failures: Vec<Failure>,
}

#[derive(Debug, Deserialize)]
struct Failure {
    error: String,
}

impl Report {
    fn name(&self) -> &'static str {
        if self.action == "seal" {
            "Encrypt files"
        } else {
            "Decrypt files"
        }
    }

    fn detail(&self) -> String {
        format!("{} of {} files", self.files_done, self.files_total)
    }

    fn progress(&self) -> Option<u8> {
        (self.bytes_total > 0).then(|| {
            u8::try_from((self.bytes_done.saturating_mul(100) / self.bytes_total).min(100))
                .unwrap_or(100)
        })
    }
}

/// The socket of the engine, `NAS_CIPHER_SOCKET` in the tests.
pub fn socket() -> PathBuf {
    utils::env_path("NAS_CIPHER_SOCKET", "/run/nas-cipher/cipher.sock")
}

fn status_file() -> PathBuf {
    utils::env_path("NAS_CIPHER_STATUS", "/run/nas-os-cipher/status")
}

fn unavailable(reason: &str) -> ApiFailure {
    ApiFailure::unavailable(format!("the encryption engine {reason}"))
}

/// One request to the engine on its socket.
async fn exchange(method: Method, path: &str, body: Bytes) -> Result<Answer, ApiFailure> {
    let stream = proxy::connect(&socket())
        .await
        .map_err(|reason| unavailable(&format!("is not answering: {reason}")))?;
    let talk = async {
        let (mut sender, connection) = hyper::client::conn::http1::handshake(TokioIo::new(stream))
            .await
            .map_err(|error| unavailable(&format!("refused the connection: {error}")))?;
        tokio::spawn(async move {
            let _ = connection.await;
        });
        let request = Request::builder()
            .method(method)
            .uri(path)
            .header(header::HOST, "nas-cipher")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Full::new(body))
            .map_err(|_| ApiFailure::bad("invalid request for the encryption engine"))?;
        let answer = sender
            .send_request(request)
            .await
            .map_err(|error| unavailable(&format!("did not answer: {error}")))?;
        let status = answer.status();
        let kind = answer.headers().get(header::CONTENT_TYPE).cloned();
        let body = answer
            .into_body()
            .collect()
            .await
            .map_err(|error| unavailable(&format!("did not finish its answer: {error}")))?
            .to_bytes();
        Ok(Answer { status, kind, body })
    };
    tokio::time::timeout(EXCHANGE_TIMEOUT, talk)
        .await
        .map_err(|_| unavailable("did not answer in time"))?
}

fn encoded(value: &impl Serialize) -> Result<Bytes, ApiFailure> {
    serde_json::to_vec(value)
        .map(Bytes::from)
        .map_err(|_| ApiFailure::bad("invalid request for the encryption engine"))
}

fn secret(value: &str) -> Result<(), ApiFailure> {
    if value.is_empty() || value.len() > MAX_SECRET {
        return Err(ApiFailure::bad("invalid password or recovery words"));
    }
    Ok(())
}

pub async fn status() -> Status {
    let installed = Component::Cipher.installed().await;
    let engine = match exchange(Method::GET, "/status", Bytes::new()).await {
        Ok(answer) if answer.status.is_success() => {
            Some(serde_json::from_slice::<EngineStatus>(&answer.body).unwrap_or_default())
        }
        _ => None,
    };
    let enabled = installed.is_some()
        && utils::systemctl(&["is-enabled", "--quiet", SERVICE], QUERY_TIMEOUT)
            .await
            .is_ok();
    let running = engine.is_some();
    let engine = engine.unwrap_or_default();
    Status {
        available: utils::is_real(Mode::Packages),
        installed: installed.is_some(),
        version: installed.flatten(),
        enabled,
        running,
        active: engine.active,
        recovery: engine.recovery,
        operation: OPERATION.lock().await.clone(),
    }
}

async fn reserve(phase: &str) -> Result<(), ApiFailure> {
    if !utils::is_real(Mode::Packages) {
        return Err(ApiFailure::unavailable(
            "Encryption engine operations are not available on this installation.",
        ));
    }
    let mut operation = OPERATION.lock().await;
    if !operation.phase.is_empty() {
        return Err(ApiFailure::bad(
            "an operation of the encryption engine is already running",
        ));
    }
    *operation = Operation {
        phase: phase.to_owned(),
        error: None,
    };
    Ok(())
}

async fn settle(result: &Result<(), String>) {
    let mut operation = OPERATION.lock().await;
    operation.phase.clear();
    operation.error = result.as_ref().err().cloned();
}

/// Runs one action of the root helper, and gives its reason when it fails.
async fn run(action: &str) -> Result<(), String> {
    let started = SystemTime::now();
    let unit = format!("nas-os-cipher@{action}.service");
    let Err(fallback) = utils::systemctl(&["start", &unit], ACTION_TIMEOUT).await else {
        return Ok(());
    };
    let path = status_file();
    let fresh = tokio::fs::metadata(&path)
        .await
        .and_then(|metadata| metadata.modified())
        .is_ok_and(|modified| modified >= started);
    let reason = if fresh {
        tokio::fs::read_to_string(&path)
            .await
            .ok()
            .map(|text| text.trim().to_owned())
            .filter(|text| !text.is_empty())
    } else {
        None
    };
    Err(reason.unwrap_or(fallback))
}

async fn act(phase: &str, action: &str) -> Result<(), ApiFailure> {
    reserve(phase).await?;
    let result = run(action).await;
    settle(&result).await;
    result.map_err(ApiFailure::unavailable)
}

/// Downloads the latest release and installs it as a task, the engine turned on at the end.
pub async fn install(db: &SqlitePool) -> Result<String, ApiFailure> {
    if Component::Cipher.installed().await.is_some() {
        return Err(ApiFailure::bad(
            "the encryption engine is already installed",
        ));
    }
    reserve("installing").await?;
    let registered = tasks::register(
        db,
        NewTask {
            id: INSTALL_TASK.to_owned(),
            source: APP.to_owned(),
            name: "Encryption engine installation".to_owned(),
            detail: "downloading".to_owned(),
            progress: None,
            pausable: false,
            cancellable: false,
        },
    )
    .await;
    if let Err(failure) = registered {
        settle(&Err(failure.1.clone())).await;
        return Err(failure);
    }

    let db = db.clone();
    tokio::spawn(async move {
        let result = async {
            updates::download(Component::Cipher, "latest").await?;
            let _ = tasks::update(
                &db,
                INSTALL_TASK,
                TaskUpdate {
                    detail: Some("installing".to_owned()),
                    progress: Some(Some(50)),
                    ..TaskUpdate::default()
                },
            )
            .await;
            run("install").await
        }
        .await;
        let (state, detail) = match &result {
            Ok(()) => (TaskState::Done, "installed".to_owned()),
            Err(reason) => (TaskState::Failed, reason.clone()),
        };
        let _ = tasks::update(
            &db,
            INSTALL_TASK,
            TaskUpdate {
                detail: Some(detail),
                progress: Some(result.is_ok().then_some(100)),
                state: Some(state),
                ..TaskUpdate::default()
            },
        )
        .await;
        settle(&result).await;
    });
    Ok(INSTALL_TASK.to_owned())
}

/// Starts the engine now and at boot, or stops it and keeps it off.
pub async fn toggle(enabled: bool) -> Result<(), ApiFailure> {
    if Component::Cipher.installed().await.is_none() {
        return Err(ApiFailure::bad("the encryption engine is not installed"));
    }
    if enabled {
        act("enabling", "enable").await
    } else {
        act("disabling", "disable").await
    }
}

/// Removes the engine. Its keys stay on the machine for a later installation.
pub async fn remove() -> Result<(), ApiFailure> {
    if Component::Cipher.installed().await.is_none() {
        return Err(ApiFailure::bad("the encryption engine is not installed"));
    }
    act("removing", "remove").await?;
    owners().clear();
    Ok(())
}

/// Installs the release the NAS update staged, the previous version back if the new one fails.
pub async fn update_installed() -> Result<(), String> {
    reserve("updating").await.map_err(|failure| failure.1)?;
    let result = run("update").await;
    settle(&result).await;
    result
}

/// Passes a request on to the engine as it is.
pub async fn forward(method: Method, path: &str, body: Bytes) -> Result<Answer, ApiFailure> {
    exchange(method, path, body).await
}

pub async fn activate(input: PasswordRequest) -> Result<Answer, ApiFailure> {
    secret(&input.password)?;
    forward(Method::POST, "/activate", encoded(&input)?).await
}

pub async fn check_recovery(input: WordsRequest) -> Result<Answer, ApiFailure> {
    secret(&input.words)?;
    forward(Method::POST, "/recovery/check", encoded(&input)?).await
}

pub async fn recovery_key_file(input: WordsRequest) -> Result<Answer, ApiFailure> {
    secret(&input.words)?;
    forward(Method::POST, "/recovery/key-file", encoded(&input)?).await
}

pub async fn change_password(input: PasswordChange) -> Result<Answer, ApiFailure> {
    secret(&input.current)?;
    secret(&input.new)?;
    forward(Method::POST, "/keys/default/password", encoded(&input)?).await
}

/// Forgets the remembered passwords, as at the end of a session. An engine that does not answer
/// has nothing to forget.
pub async fn forget() {
    let _ = exchange(Method::DELETE, "/remembered", Bytes::new()).await;
}

fn owners() -> std::sync::MutexGuard<'static, HashMap<u64, String>> {
    OWNERS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Lowercase letters, digits and `-`, never first, within `max` characters.
fn plain_name(name: &str, max: usize) -> bool {
    !name.is_empty()
        && name.len() <= max
        && !name.starts_with('-')
        && name
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
}

/// The key of a rule of an application, kept apart from the rules of the others.
pub fn rule_key(app: &str, rule: &str) -> Result<String, ApiFailure> {
    let name = format!("{app}-{rule}");
    if !plain_name(rule, MAX_RULE) || name.len() + "rule-".len() > MAX_KEY_NAME {
        return Err(ApiFailure::bad("invalid rule identifier"));
    }
    Ok(name)
}

/// A rule key named in full, as the Security Center sends it.
fn listed_key(key: &str) -> Result<&str, ApiFailure> {
    if plain_name(key, MAX_KEY_NAME - "rule-".len()) {
        Ok(key)
    } else {
        Err(ApiFailure::bad("invalid rule identifier"))
    }
}

/// The installed application a rule key belongs to, the longest id the key starts with.
pub fn owner_of<'a>(key: &str, apps: &'a [(String, String)]) -> Option<&'a (String, String)> {
    apps.iter()
        .filter(|(id, _)| {
            key.strip_prefix(id.as_str())
                .is_some_and(|rest| rest.len() > 1 && rest.starts_with('-'))
        })
        .max_by_key(|(id, _)| id.len())
}

/// The keys of the rules in the engine, each with the application that made it.
pub async fn rule_keys(apps: &[(String, String)]) -> Result<Vec<RuleKey>, ApiFailure> {
    let answer = exchange(Method::GET, "/status", Bytes::new()).await?;
    if !answer.status.is_success() {
        return Err(unavailable("does not tell its keys"));
    }
    let status: Value = serde_json::from_slice(&answer.body)
        .map_err(|_| unavailable("gave a state that cannot be read"))?;
    let keys = status
        .get("rules")
        .and_then(Value::as_array)
        .map(|rules| rules.iter().filter_map(Value::as_str).collect::<Vec<_>>())
        .unwrap_or_default();
    Ok(keys
        .into_iter()
        .map(|key| {
            let owner = owner_of(key, apps);
            RuleKey {
                key: key.to_owned(),
                app: owner.map(|(id, _)| id.clone()),
                name: owner.map(|(_, name)| name.clone()),
            }
        })
        .collect())
}

/// Removes a rule key from the Security Center, once its password is confirmed.
pub async fn remove_rule_key(key: &str, input: PasswordRequest) -> Result<Answer, ApiFailure> {
    secret(&input.password)?;
    let path = format!("/rules/{}", listed_key(key)?);
    forward(Method::DELETE, &path, encoded(&input)?).await
}

/// Changes the password of a rule key of an application.
pub async fn change_rule_password(
    app: &str,
    rule: &str,
    input: PasswordChange,
) -> Result<Answer, ApiFailure> {
    secret(&input.current)?;
    secret(&input.new)?;
    let path = format!("/keys/rule-{}/password", rule_key(app, rule)?);
    forward(Method::POST, &path, encoded(&input)?).await
}

pub async fn create_rule(
    app: &str,
    rule: &str,
    input: PasswordRequest,
) -> Result<Answer, ApiFailure> {
    secret(&input.password)?;
    let path = format!("/rules/{}", rule_key(app, rule)?);
    forward(Method::PUT, &path, encoded(&input)?).await
}

pub async fn remove_rule(
    app: &str,
    rule: &str,
    input: PasswordRequest,
) -> Result<Answer, ApiFailure> {
    secret(&input.password)?;
    let path = format!("/rules/{}", rule_key(app, rule)?);
    forward(Method::DELETE, &path, encoded(&input)?).await
}

pub async fn rule_key_file(app: &str, rule: &str) -> Result<Answer, ApiFailure> {
    let path = format!("/keys/rule-{}/key-file", rule_key(app, rule)?);
    forward(Method::GET, &path, Bytes::new()).await
}

fn path(value: &str) -> Result<(), ApiFailure> {
    if !value.starts_with('/') || value.len() > MAX_PATH {
        return Err(ApiFailure::bad("invalid path"));
    }
    Ok(())
}

/// Whether each file is encrypted, and who can open it.
pub async fn inspect(input: InspectRequest) -> Result<Answer, ApiFailure> {
    if input.paths.len() > MAX_INSPECTED {
        return Err(ApiFailure::bad("too many paths"));
    }
    input.paths.iter().try_for_each(|value| path(value))?;
    forward(Method::POST, "/inspect", encoded(&input)?).await
}

/// The content of an encrypted file, opened in memory only.
pub async fn preview(input: PreviewRequest) -> Result<Answer, ApiFailure> {
    path(&input.path)?;
    if let Some(password) = &input.password {
        secret(password)?;
    }
    if let Some(words) = &input.words {
        secret(words)?;
    }
    forward(Method::POST, "/preview", encoded(&input)?).await
}

/// Points the lock of a request at the rule key of the application asking.
fn scoped(app: &str, mut request: Value) -> Result<Value, ApiFailure> {
    let action = request.get("action").and_then(Value::as_str);
    if !matches!(action, Some("seal" | "open" | "copy")) {
        return Err(ApiFailure::bad(
            "invalid operation for the encryption engine",
        ));
    }
    if let Some(lock) = request.get_mut("lock").and_then(Value::as_object_mut) {
        if lock.get("kind").and_then(Value::as_str) == Some("rule") {
            let rule = lock
                .get("id")
                .and_then(Value::as_str)
                .ok_or_else(|| ApiFailure::bad("invalid rule identifier"))?;
            let key = rule_key(app, rule)?;
            lock.insert("id".to_owned(), Value::String(key));
        }
    }
    Ok(request)
}

/// Starts an operation on files for an application and follows it as a task of the widget.
pub async fn start_job(db: &SqlitePool, app: &str, request: Value) -> Result<Answer, ApiFailure> {
    let body = encoded(&scoped(app, request)?)?;
    let answer = forward(Method::POST, "/jobs", body).await?;
    if answer.status != StatusCode::ACCEPTED {
        return Ok(answer);
    }
    let report: Report = serde_json::from_slice(&answer.body)
        .map_err(|_| unavailable("gave a report that cannot be read"))?;
    let registered = tasks::register(
        db,
        NewTask {
            id: format!("cipher-{}", report.id),
            source: app.to_owned(),
            name: report.name().to_owned(),
            detail: report.detail(),
            progress: report.progress(),
            pausable: false,
            cancellable: true,
        },
    )
    .await;
    if let Err(failure) = registered {
        let _ = exchange(
            Method::DELETE,
            &format!("/jobs/{}", report.id),
            Bytes::new(),
        )
        .await;
        return Err(failure);
    }
    owners().insert(report.id, app.to_owned());
    tokio::spawn(watch(db.clone(), report.id));
    Ok(answer)
}

fn owns(app: &str, id: u64) -> Result<(), ApiFailure> {
    match owners().get(&id) {
        Some(owner) if owner == app => Ok(()),
        Some(_) => Err(ApiFailure::forbidden(format!(
            "{app} may only follow its own operations"
        ))),
        None => Err(ApiFailure::missing("operation not found")),
    }
}

/// The report of an operation the application started.
pub async fn job(app: &str, id: u64) -> Result<Answer, ApiFailure> {
    owns(app, id)?;
    forward(Method::GET, &format!("/jobs/{id}"), Bytes::new()).await
}

/// Stops an operation the application started. The files done so far stay done.
pub async fn cancel_job(app: &str, id: u64) -> Result<Answer, ApiFailure> {
    owns(app, id)?;
    forward(Method::DELETE, &format!("/jobs/{id}"), Bytes::new()).await
}

async fn report(id: u64) -> Result<Report, String> {
    let answer = exchange(Method::GET, &format!("/jobs/{id}"), Bytes::new())
        .await
        .map_err(|failure| failure.1)?;
    if !answer.status.is_success() {
        return Err("the encryption engine no longer knows this operation".to_owned());
    }
    serde_json::from_slice(&answer.body)
        .map_err(|_| "the encryption engine gave a report that cannot be read".to_owned())
}

/// The final state of a finished operation and what the widget says of it.
fn outcome(report: &Report) -> (TaskState, String) {
    match report.failures.first() {
        _ if report.state == "cancelled" => (TaskState::Cancelled, report.detail()),
        None => (TaskState::Done, report.detail()),
        Some(first) => (
            TaskState::Failed,
            format!(
                "{} of {} files not processed, the first because of {}",
                report.failures.len(),
                report.files_total,
                first.error
            ),
        ),
    }
}

/// Mirrors an operation of the engine into its task, and stops it when the task is stopped.
async fn watch(db: SqlitePool, id: u64) {
    let task = format!("cipher-{id}");
    let mut stopping = false;
    let mut missed = 0;
    loop {
        tokio::time::sleep(WATCH_INTERVAL).await;
        let stopped = tasks::get(&db, &task)
            .await
            .is_ok_and(|current| current.state == TaskState::Cancelled);
        if stopped && !stopping {
            stopping = true;
            let _ = exchange(Method::DELETE, &format!("/jobs/{id}"), Bytes::new()).await;
        }
        let update = match report(id).await {
            Err(_) if missed + 1 < MISSED_REPORTS => {
                missed += 1;
                continue;
            }
            Err(reason) => TaskUpdate {
                detail: Some(reason),
                state: Some(TaskState::Failed),
                ..TaskUpdate::default()
            },
            Ok(report) if report.state == "running" => {
                missed = 0;
                let _ = tasks::update(
                    &db,
                    &task,
                    TaskUpdate {
                        detail: Some(report.detail()),
                        progress: Some(report.progress()),
                        ..TaskUpdate::default()
                    },
                )
                .await;
                continue;
            }
            Ok(report) => {
                let (state, detail) = outcome(&report);
                TaskUpdate {
                    detail: Some(detail),
                    progress: Some(report.progress()),
                    state: Some(state),
                    ..TaskUpdate::default()
                }
            }
        };
        let _ = tasks::update(&db, &task, update).await;
        break;
    }
    tokio::time::sleep(REPORT_KEPT_FOR).await;
    owners().remove(&id);
}

#[cfg(test)]
#[path = "../../../tests/apps/services/cipher.rs"]
mod tests;
