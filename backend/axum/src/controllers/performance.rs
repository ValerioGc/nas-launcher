use crate::{
    http::{error::ApiFailure, extract::ValidJson, state::AppState},
    services::performance::{
        self, settings::Settings, store, Overview, Range, ServiceState, Switch, WatchdogState,
    },
};
use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    Json,
};
use serde::Deserialize;
use store::Point;
use utoipa_axum::{router::OpenApiRouter, routes};

#[derive(Deserialize)]
struct SeriesQuery {
    range: Option<String>,
}

/// Units, peaks, operations, alerts and settings of the performance tracing
#[utoipa::path(get, path = "/performance", responses((status = OK, body = Overview)))]
async fn overview(State(state): State<AppState>) -> Result<Json<Overview>, ApiFailure> {
    performance::overview(&store::shared().await?, &state.db)
        .await
        .map(Json)
}

/// The history of one unit, by minute over a day or by hour over a month
#[utoipa::path(
    get,
    path = "/performance/units/{unit}",
    params(
        ("unit" = String, Path, description = "the identifier of the unit"),
        ("range" = Option<String>, Query, description = "day (default) or month"),
    ),
    responses((status = OK, body = Vec<Point>))
)]
async fn series(
    Path(unit): Path<String>,
    Query(query): Query<SeriesQuery>,
) -> Result<Json<Vec<Point>>, ApiFailure> {
    let range = match query.range.as_deref() {
        None | Some("day") => Range::Day,
        Some("month") => Range::Month,
        Some(other) => return Err(ApiFailure::bad(format!("unknown range: {other}"))),
    };
    performance::series(&store::shared().await?, &unit, range)
        .await
        .map(Json)
}

/// Saves what the tracing notifies and its thresholds
#[utoipa::path(
    put,
    path = "/performance/settings",
    request_body = Settings,
    responses((status = OK, body = Settings))
)]
async fn save_settings(
    ValidJson(input): ValidJson<Settings>,
) -> Result<Json<Settings>, ApiFailure> {
    performance::save_settings(&store::shared().await?, input)
        .await
        .map(Json)
}

/// Turns the tracing service on or off
#[utoipa::path(
    put,
    path = "/performance/service",
    request_body = Switch,
    responses((status = OK, body = ServiceState))
)]
async fn service(ValidJson(input): ValidJson<Switch>) -> Result<Json<ServiceState>, ApiFailure> {
    performance::set_service(input.enabled).await.map(Json)
}

/// Turns the watchdog of launcher and gateway on or off, from their next start
#[utoipa::path(
    put,
    path = "/performance/watchdog",
    request_body = Switch,
    responses((status = OK, body = WatchdogState))
)]
async fn watchdog(ValidJson(input): ValidJson<Switch>) -> Result<Json<WatchdogState>, ApiFailure> {
    performance::set_watchdog(input.enabled).await.map(Json)
}

/// Removes the history of the tracing, the settings stay
#[utoipa::path(delete, path = "/performance/history", responses((status = NO_CONTENT)))]
async fn clear() -> Result<StatusCode, ApiFailure> {
    performance::clear(&store::shared().await?).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(overview))
        .routes(routes!(series))
        .routes(routes!(save_settings))
        .routes(routes!(service))
        .routes(routes!(watchdog))
        .routes(routes!(clear))
}

#[cfg(test)]
#[path = "../../tests/controllers/performance.rs"]
mod tests;
