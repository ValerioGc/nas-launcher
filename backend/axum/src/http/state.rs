//! Handler state, extracted independently as a session, a SQLite pool, the access rules
//! or the cloud disks.

use crate::{
    apps::services::nas_system_settings::access::AccessRules,
    services::{cloud::Cloud, session::Session},
};
use axum::extract::FromRef;
use sqlx::SqlitePool;

#[derive(Clone)]
pub struct AppState {
    pub session: Session,
    pub db: SqlitePool,
    pub access: AccessRules,
    pub cloud: Cloud,
}

impl AppState {
    pub fn new(db: SqlitePool) -> Self {
        Self {
            session: Session::default(),
            access: AccessRules::default(),
            cloud: Cloud::new(db.clone()),
            db,
        }
    }
}

impl FromRef<AppState> for Session {
    fn from_ref(state: &AppState) -> Self {
        state.session.clone()
    }
}

impl FromRef<AppState> for AccessRules {
    fn from_ref(state: &AppState) -> Self {
        state.access.clone()
    }
}

impl FromRef<AppState> for SqlitePool {
    fn from_ref(state: &AppState) -> Self {
        state.db.clone()
    }
}

impl FromRef<AppState> for Cloud {
    fn from_ref(state: &AppState) -> Self {
        state.cloud.clone()
    }
}
