use crate::{
    apps::services::cipher::{
        self, Answer, PasswordChange, PasswordRequest, RuleKey, Status, Toggle, WordsRequest,
    },
    http::{error::ApiFailure, extract::ValidJson, state::AppState},
    services::registry,
};
use axum::{
    body::Bytes,
    extract::{Path, State},
    http::{Method, StatusCode},
    Json,
};
use serde::Serialize;
use sqlx::SqlitePool;
use utoipa_axum::{router::OpenApiRouter, routes};

/// The task that follows the installation.
#[derive(Serialize, utoipa::ToSchema)]
struct Started {
    task: String,
}

#[utoipa::path(get, path = "/cipher", responses((status = OK, body = Status)))]
async fn status() -> Json<Status> {
    Json(cipher::status().await)
}

/// Downloads and installs the latest release of the engine, followed as a task
#[utoipa::path(post, path = "/cipher/install", responses((status = ACCEPTED, body = Started)))]
async fn install(State(db): State<SqlitePool>) -> Result<(StatusCode, Json<Started>), ApiFailure> {
    let task = cipher::install(&db).await?;
    Ok((StatusCode::ACCEPTED, Json(Started { task })))
}

#[utoipa::path(post, path = "/cipher/enabled", request_body = Toggle, responses((status = NO_CONTENT)))]
async fn toggle(ValidJson(input): ValidJson<Toggle>) -> Result<StatusCode, ApiFailure> {
    cipher::toggle(input.enabled).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Removes the engine, its keys stay on the machine
#[utoipa::path(post, path = "/cipher/remove", responses((status = NO_CONTENT)))]
async fn remove() -> Result<StatusCode, ApiFailure> {
    cipher::remove().await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Creates the default key and the recovery key, whose 24 words are returned this once only
#[utoipa::path(post, path = "/cipher/activate", request_body = PasswordRequest, responses((status = CREATED)))]
async fn activate(ValidJson(input): ValidJson<PasswordRequest>) -> Result<Answer, ApiFailure> {
    cipher::activate(input).await
}

#[utoipa::path(post, path = "/cipher/recovery/check", request_body = WordsRequest, responses((status = NO_CONTENT)))]
async fn check_recovery(ValidJson(input): ValidJson<WordsRequest>) -> Result<Answer, ApiFailure> {
    cipher::check_recovery(input).await
}

/// The recovery key for GnuPG, derived again from the words
#[utoipa::path(post, path = "/cipher/recovery/key-file", request_body = WordsRequest, responses((status = OK, content_type = "application/pgp-keys")))]
async fn recovery_key_file(
    ValidJson(input): ValidJson<WordsRequest>,
) -> Result<Answer, ApiFailure> {
    cipher::recovery_key_file(input).await
}

/// The default key for GnuPG, still locked by its password
#[utoipa::path(get, path = "/cipher/keys/default/key-file", responses((status = OK, content_type = "application/pgp-keys")))]
async fn key_file() -> Result<Answer, ApiFailure> {
    cipher::forward(Method::GET, "/keys/default/key-file", Bytes::new()).await
}

#[utoipa::path(post, path = "/cipher/keys/default/password", request_body = PasswordChange, responses((status = NO_CONTENT)))]
async fn change_password(
    ValidJson(input): ValidJson<PasswordChange>,
) -> Result<Answer, ApiFailure> {
    cipher::change_password(input).await
}

/// The keys of the rules of the applications, each with the application that made it
#[utoipa::path(get, path = "/cipher/rules", responses((status = OK, body = Vec<RuleKey>)))]
async fn rule_keys(State(db): State<SqlitePool>) -> Result<Json<Vec<RuleKey>>, ApiFailure> {
    let apps: Vec<(String, String)> = registry::installed(&db)
        .await
        .map_err(|_| ApiFailure::unavailable("the list of installed applications"))?
        .into_iter()
        .map(|app| (app.id, app.name))
        .collect();
    Ok(Json(cipher::rule_keys(&apps).await?))
}

/// Removes the key of a rule once its password is confirmed
#[utoipa::path(delete, path = "/cipher/rules/{key}", params(("key" = String, Path)), request_body = PasswordRequest, responses((status = NO_CONTENT)))]
async fn remove_rule_key(
    Path(key): Path<String>,
    ValidJson(input): ValidJson<PasswordRequest>,
) -> Result<Answer, ApiFailure> {
    cipher::remove_rule_key(&key, input).await
}

/// Forgets the remembered passwords, at the end of a session
#[utoipa::path(delete, path = "/cipher/remembered", responses((status = NO_CONTENT)))]
async fn forget() -> StatusCode {
    cipher::forget().await;
    StatusCode::NO_CONTENT
}

pub fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(status))
        .routes(routes!(install))
        .routes(routes!(toggle))
        .routes(routes!(remove))
        .routes(routes!(activate))
        .routes(routes!(check_recovery))
        .routes(routes!(recovery_key_file))
        .routes(routes!(key_file))
        .routes(routes!(change_password))
        .routes(routes!(forget))
        .routes(routes!(rule_keys))
        .routes(routes!(remove_rule_key))
}
