use crate::{
    http::{error::ApiFailure, state::AppState},
    services::health_watch::{self, Recovery},
};
use axum::{extract::Path, Json};
use utoipa_axum::{router::OpenApiRouter, routes};

/// Restarts a process that does not answer, unless it answers again
#[utoipa::path(
    post,
    path = "/processes/{id}/recover",
    params(("id" = String, Path, description = "an application, or nas-cipher for the engine")),
    responses((status = OK, body = Recovery))
)]
async fn recover(Path(id): Path<String>) -> Result<Json<Recovery>, ApiFailure> {
    health_watch::recover(&id).await.map(Json)
}

pub fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new().routes(routes!(recover))
}
