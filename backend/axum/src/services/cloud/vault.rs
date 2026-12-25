//! Credentials of the cloud disks. On the NAS the root helper seals them as systemd credentials
//! and the launcher finds them in its credentials folder when it starts. A development copy keeps
//! them in a private folder beside the database.

use super::Failure;
use crate::services::{
    database,
    packages::credentials,
    storage::cloud::{self, credential_name, CloudCredential},
};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// What opens the account of a disk. It has no `Debug`, so that it never ends in a log.
#[derive(Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Secret {
    pub client_id: String,
    pub client_secret: String,
    pub refresh_token: String,
}

#[derive(Debug, Clone)]
pub enum Vault {
    /// Sealed by the root helper, read from the credentials systemd hands over.
    Sealed,
    Folder(PathBuf),
}

impl Vault {
    pub fn of_installation() -> Self {
        if cfg!(debug_assertions) && std::env::var_os("CREDENTIALS_DIRECTORY").is_none() {
            if let Some(folder) = database::beside("cloud") {
                return Self::Folder(folder);
            }
        }
        Self::Sealed
    }

    fn folder(&self) -> Option<PathBuf> {
        match self {
            Self::Sealed => std::env::var_os("CREDENTIALS_DIRECTORY").map(PathBuf::from),
            Self::Folder(folder) => Some(folder.clone()),
        }
    }

    /// The credentials as they were when the launcher started.
    pub async fn read(&self, id: &str) -> Option<Secret> {
        let path = self.folder()?.join(credential_name(id));
        serde_json::from_slice(&tokio::fs::read(path).await.ok()?).ok()
    }

    pub async fn keep(&self, id: &str, secret: &Secret) -> Result<(), Failure> {
        let credentials = serde_json::to_string(secret).map_err(|_| Failure::Vault)?;
        match self {
            Self::Sealed => {
                let id = id.to_owned();
                cloud::send(&CloudCredential::CloudSeal { id, credentials }).await
            }
            Self::Folder(folder) => {
                let path = folder.join(credential_name(id));
                async {
                    tokio::fs::create_dir_all(folder).await?;
                    credentials::keep(&path, &credentials).await
                }
                .await
                .map_err(|error| error.to_string())
            }
        }
        .map_err(unkept)
    }

    pub async fn forget(&self, id: &str) -> Result<(), Failure> {
        match self {
            Self::Sealed => cloud::send(&CloudCredential::CloudForget { id: id.to_owned() })
                .await
                .map_err(unkept),
            Self::Folder(folder) => {
                let _ = tokio::fs::remove_file(folder.join(credential_name(id))).await;
                Ok(())
            }
        }
    }
}

fn unkept(reason: String) -> Failure {
    eprintln!("the credentials of a cloud disk were not saved or removed: {reason}");
    Failure::Vault
}
