//! Credentials of the cloud disks, sealed by the root storage helper as systemd credentials that
//! only this machine opens. systemd hands them back to the launcher when it starts.

use super::crypt::{
    self,
    root::{credstore, seal, Secret},
    Answer,
};
use serde::{Deserialize, Serialize};
use std::time::Duration;

const ANSWER_WITHIN: Duration = Duration::from_secs(90);
/// More than the credentials of any service take.
const LONGEST: usize = 16 * 1024;

/// Request to the root storage helper, never logged since it carries the credentials.
#[derive(Clone, Deserialize, Serialize)]
#[serde(tag = "op", rename_all = "camelCase", deny_unknown_fields)]
pub enum CloudCredential {
    CloudSeal { id: String, credentials: String },
    CloudForget { id: String },
}

/// Name of the credential of a disk, both sealed and as systemd hands it to the launcher.
pub fn credential_name(id: &str) -> String {
    format!("nas-os.cloud-{id}")
}

pub fn valid_id(id: &str) -> bool {
    id.strip_prefix("c-").is_some_and(|hex| {
        hex.len() == 12
            && hex
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    })
}

fn validate(request: &CloudCredential) -> Result<(), String> {
    let (CloudCredential::CloudSeal { id, .. } | CloudCredential::CloudForget { id }) = request;
    if !valid_id(id) {
        return Err("invalid cloud disk".to_owned());
    }
    match request {
        CloudCredential::CloudSeal { credentials, .. }
            if credentials.is_empty()
                || credentials.len() > LONGEST
                || credentials.chars().any(char::is_control) =>
        {
            Err("invalid credentials".to_owned())
        }
        _ => Ok(()),
    }
}

/// Hands a request to the root helper.
pub async fn send(request: &CloudCredential) -> Result<(), String> {
    validate(request)?;
    crypt::send(request, ANSWER_WITHIN).await.map(drop)
}

/// Seals or removes the credentials of a disk, inside the root helper.
pub(super) fn run(request: &CloudCredential) -> Result<Answer, String> {
    validate(request)?;
    match request {
        CloudCredential::CloudSeal { id, credentials } => {
            let name = credential_name(id);
            let plain = Secret::write("cloud", credentials.as_bytes())?;
            seal(&name, &plain, &credstore().join(&name), "the credentials")?;
        }
        CloudCredential::CloudForget { id } => {
            match std::fs::remove_file(credstore().join(credential_name(id))) {
                Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
                    return Err(format!("the credentials cannot be removed: {error}"))
                }
                _ => {}
            }
        }
    }
    Ok(Answer::default())
}

#[cfg(test)]
#[path = "../../../tests/services/storage/cloud.rs"]
mod tests;
