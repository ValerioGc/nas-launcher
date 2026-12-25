//! Files of the cloud disks for the applications that declare `permissions.cloud`, `read` to
//! browse and download, `write` to upload and move to the trash too.

use crate::{
    http::{app_channel::Caller, error::ApiFailure, extract::ValidJson, state::AppState},
    services::{
        cloud::{valid_entry, Cloud, CloudDisk, Entry, Failure, Listing, NewFile, Usage},
        manifest::{self, CloudAccess},
    },
};
use axum::{
    body::Body,
    extract::{Path, Query, Request, State},
    http::{header, StatusCode},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{delete, get, post},
    Extension, Json, Router,
};
use serde::Deserialize;

/// Lets through only an application whose manifest asks for the access a route needs.
async fn allow(caller: &Caller, needs: CloudAccess, request: Request, next: Next) -> Response {
    let access = manifest::read(&caller.0).await.and_then(|app| app.cloud);
    if grants(access, needs) {
        return next.run(request).await;
    }
    ApiFailure::forbidden(format!("{} does not ask for permissions.cloud", caller.0))
        .into_response()
}

fn grants(access: Option<CloudAccess>, needs: CloudAccess) -> bool {
    access == Some(CloudAccess::Write) || access == Some(needs)
}

async fn readers(Extension(caller): Extension<Caller>, request: Request, next: Next) -> Response {
    allow(&caller, CloudAccess::Read, request, next).await
}

async fn writers(Extension(caller): Extension<Caller>, request: Request, next: Next) -> Response {
    allow(&caller, CloudAccess::Write, request, next).await
}

/// Refuses an identifier that could change the address of a request to the service.
fn entries<'a>(ids: impl IntoIterator<Item = Option<&'a String>>) -> Result<(), ApiFailure> {
    if ids.into_iter().flatten().all(|id| valid_entry(id)) {
        Ok(())
    } else {
        Err(Failure::Missing.into())
    }
}

async fn disks(State(cloud): State<Cloud>) -> Result<Json<Vec<CloudDisk>>, ApiFailure> {
    Ok(Json(cloud.list().await?.disks))
}

async fn usage(
    State(cloud): State<Cloud>,
    Path(id): Path<String>,
) -> Result<Json<Usage>, ApiFailure> {
    Ok(cloud.usage(&id).await.map(Json)?)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FolderQuery {
    folder: Option<String>,
    page: Option<String>,
}

async fn files(
    State(cloud): State<Cloud>,
    Path(id): Path<String>,
    Query(query): Query<FolderQuery>,
) -> Result<Json<Listing>, ApiFailure> {
    entries([query.folder.as_ref()])?;
    Ok(cloud
        .files(&id, query.folder.as_deref(), query.page.as_deref())
        .await
        .map(Json)?)
}

async fn content(
    State(cloud): State<Cloud>,
    Path((id, file)): Path<(String, String)>,
) -> Result<Response, ApiFailure> {
    entries([Some(&file)])?;
    let (body, size) = cloud.download(&id, &file).await?;
    let mut response = ([(header::CONTENT_TYPE, "application/octet-stream")], body).into_response();
    if let Some(size) = size {
        response
            .headers_mut()
            .insert(header::CONTENT_LENGTH, size.into());
    }
    Ok(response)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NewFolder {
    parent: Option<String>,
    name: String,
}

/// The folder with that name, made when missing.
async fn folder(
    State(cloud): State<Cloud>,
    Path(id): Path<String>,
    ValidJson(input): ValidJson<NewFolder>,
) -> Result<Json<Entry>, ApiFailure> {
    entries([input.parent.as_ref()])?;
    Ok(cloud
        .folder(&id, input.parent.as_deref(), &input.name)
        .await
        .map(Json)?)
}

/// Uploads the body of the request as a file.
async fn upload(
    State(cloud): State<Cloud>,
    Path(id): Path<String>,
    Query(file): Query<NewFile>,
    content: Body,
) -> Result<Json<Entry>, ApiFailure> {
    entries([file.parent.as_ref(), file.replace.as_ref()])?;
    Ok(cloud.upload(&id, file, content).await.map(Json)?)
}

async fn trash(
    State(cloud): State<Cloud>,
    Path((id, file)): Path<(String, String)>,
) -> Result<StatusCode, ApiFailure> {
    entries([Some(&file)])?;
    cloud.trash(&id, &file).await?;
    Ok(StatusCode::NO_CONTENT)
}

fn reading() -> Router<AppState> {
    Router::new()
        .route("/api/cloud", get(disks))
        .route("/api/cloud/{id}/usage", get(usage))
        .route("/api/cloud/{id}/files", get(files))
        .route("/api/cloud/{id}/files/{file}/content", get(content))
}

fn writing() -> Router<AppState> {
    Router::new()
        .route("/api/cloud/{id}/files", post(upload))
        .route("/api/cloud/{id}/files/{file}", delete(trash))
        .route("/api/cloud/{id}/folders", post(folder))
}

pub fn routes() -> Router<AppState> {
    reading()
        .route_layer(middleware::from_fn(readers))
        .merge(writing().route_layer(middleware::from_fn(writers)))
}

#[cfg(test)]
#[path = "../../../tests/controllers/app_channel/cloud.rs"]
mod tests;
