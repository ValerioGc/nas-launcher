use crate::{
    apps::services::nas_system_settings::ssh::{self, SshAccess, SshStatus},
    http::{
        error::ApiFailure,
        extract::{Reauthenticated, ValidJson},
        state::AppState,
    },
};
use axum::{extract::State, Json};
use sqlx::SqlitePool;
use std::future::Future;
use utoipa_axum::{router::OpenApiRouter, routes};

/// Whether the administrator of the machine can connect over SSH from the local network
#[utoipa::path(get, path = "/settings/ssh", responses((status = OK, body = SshStatus)))]
async fn status() -> Result<Json<SshStatus>, ApiFailure> {
    ssh::status().await.map(Json)
}

/// Turns SSH on, or changes how sign-ins are accepted. The gateway checks the password first.
#[utoipa::path(
    put,
    path = "/settings/ssh",
    request_body = SshAccess,
    responses(
        (status = OK, body = SshStatus),
        (status = FORBIDDEN, description = "the password was not confirmed by the gateway"),
        (status = SERVICE_UNAVAILABLE, description = "SSH was not applied, or is not managed here")
    )
)]
async fn enable(
    State(db): State<SqlitePool>,
    _: Reauthenticated,
    ValidJson(input): ValidJson<SshAccess>,
) -> Result<Json<SshStatus>, ApiFailure> {
    to_the_end(async move { ssh::enable(&db, input).await }).await
}

/// Turns SSH off. Open sessions stay open.
#[utoipa::path(post, path = "/settings/ssh/off", responses((status = OK, body = SshStatus)))]
async fn disable(State(db): State<SqlitePool>) -> Result<Json<SshStatus>, ApiFailure> {
    to_the_end(async move { ssh::disable(&db).await }).await
}

/// A client that goes away must not leave the change half done.
async fn to_the_end(
    change: impl Future<Output = Result<SshStatus, ApiFailure>> + Send + 'static,
) -> Result<Json<SshStatus>, ApiFailure> {
    tokio::spawn(change)
        .await
        .map_err(|_| ApiFailure::unavailable("the SSH change stopped"))?
        .map(Json)
}

pub fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(status, enable))
        .routes(routes!(disable))
}
