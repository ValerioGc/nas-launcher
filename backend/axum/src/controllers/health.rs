use crate::{
    http::{error::ApiFailure, state::AppState},
    services::registry,
    utils::now_ms,
};
use axum::{extract::State, Json};
use serde::Serialize;
use sqlx::SqlitePool;
use std::sync::LazyLock;
use utoipa::ToSchema;
use utoipa_axum::{router::OpenApiRouter, routes};

/// Service state returned by the health check.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ToSchema)]
pub struct Health {
    pub status: &'static str,
    pub version: &'static str,
}

#[utoipa::path(get, path = "/health", responses((status = OK, body = Health)))]
pub async fn health(State(db): State<SqlitePool>) -> Result<Json<Health>, ApiFailure> {
    sqlx::query("SELECT 1")
        .execute(&db)
        .await
        .map_err(|_| ApiFailure::unavailable("database unavailable"))?;
    Ok(Json(Health {
        status: "ok",
        version: env!("CARGO_PKG_VERSION"),
    }))
}

static STARTED_AT: LazyLock<i64> = LazyLock::new(now_ms);

#[derive(Serialize, ToSchema)]
struct BackendStatus {
    service: &'static str,
    version: &'static str,
    online: bool,
    /// When the launcher started, in milliseconds.
    started_at: i64,
    system_apps: usize,
}

/// Service name and version and the number of system applications
#[utoipa::path(get, path = "/status", responses((status = OK, body = BackendStatus)))]
async fn status() -> Json<BackendStatus> {
    Json(BackendStatus {
        service: env!("CARGO_PKG_NAME"),
        version: env!("CARGO_PKG_VERSION"),
        online: true,
        started_at: *STARTED_AT,
        system_apps: registry::SYSTEM.len(),
    })
}

pub fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new().routes(routes!(status))
}

pub fn health_routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new().routes(routes!(health))
}

pub async fn not_found() -> ApiFailure {
    ApiFailure::missing("resource not found")
}
