//! Cloud disks for the disk manager. No answer carries a credential.

use super::storage::secure;
use crate::{
    http::{error::ApiFailure, extract::ValidJson, state::AppState},
    services::cloud::{Cloud, CloudDisks, CloudRequest, Usage},
};
use axum::{
    extract::{Path, State},
    http::HeaderMap,
    Json,
};
use utoipa_axum::{router::OpenApiRouter, routes};

/// The cloud disks and the authorization under way, if any.
#[utoipa::path(get, path = "/storage/cloud", responses((status = OK, body = CloudDisks)))]
async fn list(State(cloud): State<Cloud>) -> Result<Json<CloudDisks>, ApiFailure> {
    cloud.list().await.map(Json)
}

/// Connects, changes or forgets a cloud disk.
#[utoipa::path(
    post,
    path = "/storage/cloud",
    request_body = CloudRequest,
    responses((status = OK, body = CloudDisks))
)]
async fn request(
    State(cloud): State<Cloud>,
    headers: HeaderMap,
    ValidJson(input): ValidJson<CloudRequest>,
) -> Result<Json<CloudDisks>, ApiFailure> {
    if input.carries_secret() {
        secure(&headers)?;
    }
    cloud.request(input).await.map(Json)
}

/// The account of a cloud disk and its room.
#[utoipa::path(
    get,
    path = "/storage/cloud/{id}/usage",
    params(("id" = String, Path)),
    responses((status = OK, body = Usage))
)]
async fn usage(
    State(cloud): State<Cloud>,
    Path(id): Path<String>,
) -> Result<Json<Usage>, ApiFailure> {
    Ok(cloud.usage(&id).await.map(Json)?)
}

pub fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(list, request))
        .routes(routes!(usage))
}

#[cfg(test)]
#[path = "../../tests/controllers/cloud.rs"]
mod tests;
