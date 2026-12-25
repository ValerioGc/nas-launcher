//! Google Drive through its public API, with the `drive.file` scope, which reaches only the files
//! this NAS created. The account signs in with a code typed on Google's own page, so its password
//! never reaches the NAS. Requests refused for load are tried again, respecting `Retry-After`.

use super::{Entry, Failure, Listing, NewFile, Usage};
use axum::body::Bytes;
use reqwest::{
    header::{CONTENT_LENGTH, CONTENT_RANGE, LOCATION, RANGE, RETRY_AFTER},
    RequestBuilder, Response, StatusCode, Url,
};
use serde::{de::DeserializeOwned, Deserialize};
use serde_json::{json, Value};
use std::time::Duration;

const SCOPE: &str = "https://www.googleapis.com/auth/drive.file";
const FOLDER: &str = "application/vnd.google-apps.folder";
const ENTRY_FIELDS: &str = "id,name,mimeType,size,modifiedTime,sha256Checksum,appProperties";
/// The private property that keeps the note of an application on a file.
const NOTE: &str = "nasNote";
const CALL_TIMEOUT: Duration = Duration::from_secs(30);
/// A chunk on a slow line takes minutes.
const CHUNK_TIMEOUT: Duration = Duration::from_secs(15 * 60);
const TRIES: u32 = 6;
const LONGEST_WAIT: Duration = Duration::from_secs(60);

/// The client of the project the owner of the NAS registered on Google Cloud.
#[derive(Clone, Copy)]
pub struct Client<'a> {
    pub id: &'a str,
    pub secret: &'a str,
}

/// Code the person types on the page of Google.
#[derive(Debug, Clone, Deserialize)]
pub struct Device {
    pub device_code: String,
    pub user_code: String,
    #[serde(alias = "verification_uri")]
    pub verification_url: String,
    pub expires_in: u64,
    #[serde(default = "five")]
    pub interval: u64,
}

fn five() -> u64 {
    5
}

#[derive(Clone, Deserialize)]
pub struct Tokens {
    pub access_token: String,
    pub expires_in: u64,
    #[serde(default)]
    pub refresh_token: Option<String>,
}

/// Where an authorization stands.
pub enum Poll {
    Waiting,
    /// Google asks for longer pauses between the questions.
    Slower,
    Granted(Tokens),
    Denied,
    Expired,
}

/// What a chunk leaves to do.
#[derive(Debug, PartialEq, Eq)]
pub enum Step {
    More,
    Done(Entry),
}

#[derive(Clone)]
pub struct Google {
    pub http: reqwest::Client,
    pub accounts: String,
    pub api: String,
    /// First pause before a request is tried again, doubled at every try.
    pub pause: Duration,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawEntry {
    id: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    mime_type: String,
    #[serde(default)]
    size: Option<String>,
    #[serde(default)]
    modified_time: Option<String>,
    #[serde(default)]
    sha256_checksum: Option<String>,
    #[serde(default)]
    app_properties: std::collections::HashMap<String, String>,
}

impl From<RawEntry> for Entry {
    fn from(mut raw: RawEntry) -> Self {
        Self {
            folder: raw.mime_type == FOLDER,
            size: raw.size.and_then(|size| size.parse().ok()).unwrap_or(0),
            modified: raw.modified_time.as_deref().and_then(milliseconds),
            note: raw.app_properties.remove(NOTE),
            sha256: raw.sha256_checksum,
            id: raw.id,
            name: raw.name,
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawListing {
    #[serde(default)]
    files: Vec<RawEntry>,
    #[serde(default)]
    next_page_token: Option<String>,
}

/// Days since the epoch of a date of the Gregorian calendar.
fn days_of(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let of_era = year.rem_euclid(400);
    let of_year = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    era * 146_097 + of_era * 365 + of_era / 4 - of_era / 100 + of_year - 719_468
}

/// Unix milliseconds of a UTC time as Drive writes it, like `2026-12-25T10:20:30.123Z`.
pub fn milliseconds(text: &str) -> Option<i64> {
    let (date, time) = text.strip_suffix('Z')?.split_once('T')?;
    let mut date = date.split('-').map(|part| part.parse::<i64>().ok());
    let (year, month, day) = (date.next()??, date.next()??, date.next()??);
    let (clock, fraction) = time.split_once('.').unwrap_or((time, "0"));
    let mut clock = clock.split(':').map(|part| part.parse::<i64>().ok());
    let (hour, minute, second) = (clock.next()??, clock.next()??, clock.next()??);
    let thousandths: i64 = format!("{fraction:0<3}").get(..3)?.parse().ok()?;
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    let seconds = days_of(year, month, day) * 86_400 + hour * 3600 + minute * 60 + second;
    Some(seconds * 1000 + thousandths)
}

/// The reverse of [`milliseconds`].
pub fn timestamp(at: i64) -> String {
    let (days, rest) = (at.div_euclid(86_400_000), at.rem_euclid(86_400_000));
    let shifted = days + 719_468;
    let era = shifted.div_euclid(146_097);
    let of_era = shifted.rem_euclid(146_097);
    let year_of_era = (of_era - of_era / 1460 + of_era / 36_524 - of_era / 146_096) / 365;
    let of_year = of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted_month = (5 * of_year + 2) / 153;
    let day = of_year - (153 * shifted_month + 2) / 5 + 1;
    let month = if shifted_month < 10 {
        shifted_month + 3
    } else {
        shifted_month - 9
    };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}.{:03}Z",
        rest / 3_600_000,
        rest / 60_000 % 60,
        rest / 1000 % 60,
        rest % 1000
    )
}

/// A text inside the quotes of a search of Drive.
fn quoted(text: &str) -> String {
    text.replace('\\', "\\\\").replace('\'', "\\'")
}

/// What a refusal means, and whether the same request may pass later.
pub fn meaning(status: StatusCode, reason: &str) -> (Failure, bool) {
    match (status.as_u16(), reason) {
        (_, "storageQuotaExceeded") => (Failure::Full, false),
        (_, "quotaExceeded" | "dailyLimitExceeded" | "uploadLimitExceeded") => {
            (Failure::Limit, false)
        }
        (_, "accessNotConfigured" | "SERVICE_DISABLED") => (Failure::ApiDisabled, false),
        (_, "rateLimitExceeded" | "userRateLimitExceeded") | (429, _) => (Failure::Limit, true),
        (401, _) => (Failure::Unauthorized, false),
        (404 | 410, _) => (Failure::Missing, false),
        (500..=599, _) => (Failure::Offline, true),
        _ => (Failure::Refused, false),
    }
}

/// The reason inside the error of Drive or of the accounts of Google.
fn reason_of(body: &Value) -> String {
    let error = &body["error"];
    error
        .as_str()
        .or_else(|| error["errors"][0]["reason"].as_str())
        .or_else(|| error["status"].as_str())
        .unwrap_or_default()
        .to_owned()
}

fn told_wait(response: &Response) -> Option<Duration> {
    let seconds = response.headers().get(RETRY_AFTER)?.to_str().ok()?;
    Some(Duration::from_secs(seconds.trim().parse().ok()?).min(LONGEST_WAIT))
}

/// Reads a refusal. The log carries only the status and the reason, never a token or an address.
async fn refusal(response: Response) -> (Failure, bool, Option<Duration>) {
    let (status, wait) = (response.status(), told_wait(&response));
    let body = response.json::<Value>().await.unwrap_or_default();
    let reason = reason_of(&body);
    let (failure, again) = meaning(status, &reason);
    if failure != Failure::Missing && failure != Failure::Unauthorized {
        eprintln!("Google Drive answered {status} ({reason})");
    }
    (failure, again, wait)
}

fn unreachable(error: reqwest::Error) -> Failure {
    eprintln!("Google Drive is not reachable: {}", error.without_url());
    Failure::Offline
}

async fn read<T: DeserializeOwned>(response: Response) -> Result<T, Failure> {
    response.json().await.map_err(unreachable)
}

impl Google {
    async fn wait(&self, tried: u32, told: Option<Duration>) {
        let grown = self.pause.saturating_mul(1 << tried.min(8));
        tokio::time::sleep(told.unwrap_or(grown).min(LONGEST_WAIT)).await;
    }

    /// Sends a request, again while the service is busy or does not answer.
    async fn call(&self, build: impl Fn() -> RequestBuilder) -> Result<Response, Failure> {
        let mut tried = 0;
        loop {
            let (failure, again, told) = match build().timeout(CALL_TIMEOUT).send().await {
                Ok(response) if response.status().is_success() => return Ok(response),
                Ok(response) => refusal(response).await,
                Err(error) => (unreachable(error), true, None),
            };
            tried += 1;
            if !again || tried >= TRIES {
                return Err(failure);
            }
            self.wait(tried - 1, told).await;
        }
    }

    /// Asks the accounts of Google, whose refusals are answers of the sign-in.
    async fn sign_in<T: DeserializeOwned>(
        &self,
        path: &str,
        form: &[(&str, &str)],
    ) -> Result<Result<T, String>, Failure> {
        let body = url::form_urlencoded::Serializer::new(String::new())
            .extend_pairs(form)
            .finish();
        let response = self
            .http
            .post(format!("{}{path}", self.accounts))
            .header("content-type", "application/x-www-form-urlencoded")
            .body(body)
            .timeout(CALL_TIMEOUT)
            .send()
            .await
            .map_err(unreachable)?;
        let status = response.status();
        if status.is_success() {
            return read(response).await.map(Ok);
        }
        if status.is_server_error() {
            return Err(Failure::Offline);
        }
        let body = response.json::<Value>().await.unwrap_or_default();
        Ok(Err(reason_of(&body)))
    }

    /// Starts an authorization of the account.
    pub async fn device(&self, client: Client<'_>) -> Result<Device, Failure> {
        let form = [("client_id", client.id), ("scope", SCOPE)];
        let device: Device = self
            .sign_in("/device/code", &form)
            .await?
            .map_err(|reason| {
                eprintln!("Google refused the registered client ({reason})");
                Failure::Client
            })?;
        Url::parse(&device.verification_url)
            .ok()
            .filter(|url| url.scheme() == "https")
            .ok_or(Failure::Refused)?;
        Ok(device)
    }

    pub async fn poll(&self, client: Client<'_>, device_code: &str) -> Result<Poll, Failure> {
        let form = [
            ("client_id", client.id),
            ("client_secret", client.secret),
            ("device_code", device_code),
            ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
        ];
        match self.sign_in::<Tokens>("/token", &form).await? {
            Ok(tokens) => Ok(Poll::Granted(tokens)),
            Err(reason) => match reason.as_str() {
                "authorization_pending" => Ok(Poll::Waiting),
                "slow_down" => Ok(Poll::Slower),
                "access_denied" => Ok(Poll::Denied),
                "expired_token" | "invalid_grant" => Ok(Poll::Expired),
                _ => {
                    eprintln!("Google refused the authorization ({reason})");
                    Err(Failure::Client)
                }
            },
        }
    }

    /// A new access token. A refresh token Google no longer takes means the access was withdrawn.
    pub async fn refresh(&self, client: Client<'_>, refresh: &str) -> Result<Tokens, Failure> {
        let form = [
            ("client_id", client.id),
            ("client_secret", client.secret),
            ("refresh_token", refresh),
            ("grant_type", "refresh_token"),
        ];
        self.sign_in("/token", &form).await?.map_err(|reason| {
            eprintln!("Google refused to renew the access ({reason})");
            Failure::Unauthorized
        })
    }

    pub async fn revoke(&self, refresh: &str) -> Result<(), Failure> {
        self.sign_in::<Value>("/revoke", &[("token", refresh)])
            .await
            .map(drop)
    }

    fn drive(&self, path: &str) -> String {
        format!("{}/drive/v3{path}", self.api)
    }

    pub async fn usage(&self, token: &str) -> Result<Usage, Failure> {
        let response = self
            .call(|| {
                self.http
                    .get(self.drive("/about?fields=user(emailAddress),storageQuota(limit,usage)"))
                    .bearer_auth(token)
            })
            .await?;
        let body: Value = read(response).await?;
        let number = |value: &Value| value.as_str().and_then(|text| text.parse().ok());
        Ok(Usage {
            account: body["user"]["emailAddress"]
                .as_str()
                .unwrap_or_default()
                .to_owned(),
            used: number(&body["storageQuota"]["usage"]).unwrap_or(0),
            total: number(&body["storageQuota"]["limit"]),
        })
    }

    async fn search(
        &self,
        token: &str,
        query: &str,
        page: Option<&str>,
    ) -> Result<Listing, Failure> {
        let fields = format!("nextPageToken,files({ENTRY_FIELDS})");
        let mut url = Url::parse(&self.drive("/files")).map_err(|_| Failure::Refused)?;
        url.query_pairs_mut()
            .append_pair("q", query)
            .append_pair("fields", &fields)
            .append_pair("orderBy", "folder,name_natural")
            .append_pair("pageSize", "500");
        if let Some(page) = page {
            url.query_pairs_mut().append_pair("pageToken", page);
        }
        let response = self
            .call(|| self.http.get(url.clone()).bearer_auth(token))
            .await?;
        let raw: RawListing = read(response).await?;
        Ok(Listing {
            files: raw.files.into_iter().map(Entry::from).collect(),
            next: raw.next_page_token,
        })
    }

    pub async fn list(
        &self,
        token: &str,
        folder: &str,
        page: Option<&str>,
    ) -> Result<Listing, Failure> {
        let query = format!("'{}' in parents and trashed = false", quoted(folder));
        self.search(token, &query, page).await
    }

    /// The folder with that name in `parent`, made when missing.
    pub async fn folder(&self, token: &str, parent: &str, name: &str) -> Result<Entry, Failure> {
        let query = format!(
            "'{}' in parents and trashed = false and mimeType = '{FOLDER}' and name = '{}'",
            quoted(parent),
            quoted(name)
        );
        if let Some(found) = self.search(token, &query, None).await?.files.pop() {
            return Ok(found);
        }
        let body = json!({ "name": name, "mimeType": FOLDER, "parents": [parent] });
        let response = self
            .call(|| {
                self.http
                    .post(self.drive(&format!("/files?fields={ENTRY_FIELDS}")))
                    .bearer_auth(token)
                    .json(&body)
            })
            .await?;
        read::<RawEntry>(response).await.map(Entry::from)
    }

    /// Whether the folder is still there and not in the trash.
    pub async fn has_folder(&self, token: &str, id: &str) -> Result<bool, Failure> {
        let found = self
            .call(|| {
                self.http
                    .get(self.drive(&format!("/files/{id}?fields=trashed")))
                    .bearer_auth(token)
            })
            .await;
        match found {
            Ok(response) => Ok(read::<Value>(response).await?["trashed"] == json!(false)),
            Err(Failure::Missing) => Ok(false),
            Err(failure) => Err(failure),
        }
    }

    /// Moves a file or a folder to the trash of Drive, where it stays for thirty days.
    pub async fn trash(&self, token: &str, id: &str) -> Result<(), Failure> {
        self.call(|| {
            self.http
                .patch(self.drive(&format!("/files/{id}?fields=id")))
                .bearer_auth(token)
                .json(&json!({ "trashed": true }))
        })
        .await
        .map(drop)
    }

    /// Opens the content of a file, which the caller reads as it comes.
    pub async fn download(&self, token: &str, id: &str) -> Result<Response, Failure> {
        let opening = self
            .http
            .get(self.drive(&format!("/files/{id}?alt=media")))
            .bearer_auth(token)
            .send();
        let response = tokio::time::timeout(CALL_TIMEOUT, opening)
            .await
            .map_err(|_| Failure::Offline)?
            .map_err(unreachable)?;
        if response.status().is_success() {
            Ok(response)
        } else {
            Err(refusal(response).await.0)
        }
    }

    /// Opens an upload and returns the address its chunks go to.
    pub async fn open(&self, token: &str, parent: &str, file: &NewFile) -> Result<Url, Failure> {
        let mut about = json!({ "name": file.name });
        if let Some(modified) = file.modified {
            about["modifiedTime"] = json!(timestamp(modified));
        }
        if let Some(note) = &file.note {
            about["appProperties"] = json!({ NOTE: note });
        }
        let base = format!("{}/upload/drive/v3/files", self.api);
        let query = format!("uploadType=resumable&fields={ENTRY_FIELDS}");
        if file.replace.is_none() {
            about["parents"] = json!([parent]);
        }
        let response = self
            .call(|| {
                let request = match &file.replace {
                    Some(id) => self.http.patch(format!("{base}/{id}?{query}")),
                    None => self.http.post(format!("{base}?{query}")),
                };
                request
                    .bearer_auth(token)
                    .header("x-upload-content-type", "application/octet-stream")
                    .header("x-upload-content-length", file.size)
                    .json(&about)
            })
            .await?;
        let address = response
            .headers()
            .get(LOCATION)
            .and_then(|value| value.to_str().ok())
            .and_then(|text| Url::parse(text).ok());
        // The chunks go only to the service itself, never to another address of an answer.
        let service = Url::parse(&self.api).map_err(|_| Failure::Refused)?;
        address
            .filter(|address| address.origin() == service.origin())
            .ok_or(Failure::Refused)
    }

    /// Sends one chunk. After an error it asks how much arrived and goes on from there, so a line
    /// that drops for a while does not start the file again.
    pub async fn chunk(
        &self,
        session: &Url,
        bytes: Bytes,
        from: u64,
        total: u64,
    ) -> Result<Step, Failure> {
        let end = from + bytes.len() as u64;
        let (mut at, mut asking, mut tried) = (from, bytes.is_empty(), 0);
        loop {
            let (body, range) = if asking {
                (Bytes::new(), format!("bytes */{total}"))
            } else {
                let body = bytes.slice((at - from) as usize..);
                (body, format!("bytes {at}-{}/{total}", end - 1))
            };
            let sent = self
                .http
                .put(session.clone())
                .header(CONTENT_RANGE, range)
                .header(CONTENT_LENGTH, body.len())
                .timeout(CHUNK_TIMEOUT)
                .body(body)
                .send()
                .await;
            let (failure, again, told) = match sent {
                Ok(response) if response.status().is_success() => {
                    return read::<RawEntry>(response)
                        .await
                        .map(|raw| Step::Done(raw.into()));
                }
                Ok(response) if response.status() == StatusCode::PERMANENT_REDIRECT => {
                    let arrived = arrived(&response);
                    if arrived == end {
                        return Ok(Step::More);
                    }
                    if !(from..end).contains(&arrived) {
                        return Err(Failure::Incomplete);
                    }
                    let progressed = arrived > at;
                    at = arrived;
                    if progressed {
                        tried = 0;
                    }
                    if asking || progressed {
                        asking = false;
                        continue;
                    }
                    (Failure::Offline, true, None)
                }
                Ok(response) => refusal(response).await,
                Err(error) => (unreachable(error), true, None),
            };
            tried += 1;
            if !again || tried >= TRIES {
                return Err(failure);
            }
            self.wait(tried - 1, told).await;
            asking = true;
        }
    }
}

/// How many bytes an upload holds, from the last one its answer names.
fn arrived(response: &Response) -> u64 {
    response
        .headers()
        .get(RANGE)
        .and_then(|value| value.to_str().ok())
        .and_then(|text| text.rsplit_once('-'))
        .and_then(|(_, last)| last.parse::<u64>().ok())
        .map_or(0, |last| last + 1)
}

#[cfg(test)]
#[path = "../../../tests/services/cloud/google.rs"]
mod tests;
