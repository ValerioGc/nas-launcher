use crate::{
    apps::services::nas_system_settings::reset::{self, Action, ResetState},
    http::{error::ApiFailure, extract::Reauthenticated, state::AppState},
};
use axum::{http::StatusCode, Json};
use utoipa_axum::{router::OpenApiRouter, routes};

/// Whether the NAS can be reset here
#[utoipa::path(get, path = "/system/reset", responses((status = OK, body = ResetState)))]
async fn state() -> Json<ResetState> {
    Json(reset::state(Action::Reset).await)
}

/// Resets the NAS and starts the wizard again. The gateway checks the password first.
#[utoipa::path(
    post,
    path = "/system/reset",
    responses(
        (status = ACCEPTED, body = ResetState),
        (status = FORBIDDEN, description = "the password was not confirmed by the gateway"),
        (status = SERVICE_UNAVAILABLE, description = "the reset is not possible here")
    )
)]
async fn start(_: Reauthenticated) -> Result<(StatusCode, Json<ResetState>), ApiFailure> {
    reset::start(Action::Reset)
        .await
        .map(|state| (StatusCode::ACCEPTED, Json(state)))
}

/// Whether the whole NAS can be removed here
#[utoipa::path(get, path = "/system/removal", responses((status = OK, body = ResetState)))]
async fn removal() -> Json<ResetState> {
    Json(reset::state(Action::Removal).await)
}

/// Removes the NAS from the machine, data disks excluded. The gateway checks the password first.
#[utoipa::path(
    post,
    path = "/system/removal",
    responses(
        (status = ACCEPTED, body = ResetState),
        (status = FORBIDDEN, description = "the password was not confirmed by the gateway"),
        (status = SERVICE_UNAVAILABLE, description = "the removal is not possible here")
    )
)]
async fn remove(_: Reauthenticated) -> Result<(StatusCode, Json<ResetState>), ApiFailure> {
    reset::start(Action::Removal)
        .await
        .map(|state| (StatusCode::ACCEPTED, Json(state)))
}

pub fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(state, start))
        .routes(routes!(removal, remove))
}
