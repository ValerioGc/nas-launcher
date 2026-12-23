//! GitHub/GitLab release checks and bounded streaming downloads.
//! API base URLs can be overridden to test package installation against a local forge.

use crate::{
    services::packages::catalogue::Provider,
    utils::{self, Mode},
};
use serde::Deserialize;
use std::{
    collections::HashMap,
    hash::{DefaultHasher, Hash, Hasher},
    path::Path,
    sync::{LazyLock, Mutex},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tokio::io::{AsyncWriteExt, BufWriter};

const CHECK_TIMEOUT: Duration = Duration::from_secs(20);
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(600);
/// How long a release already read answers a check that does not need a fresh one.
pub const RECENT: Duration = Duration::from_secs(600);
/// The wait assumed when a forge stops the requests without saying until when.
const UNTOLD_WAIT: Duration = Duration::from_secs(60);

static MEMORY: LazyLock<Mutex<Memory>> = LazyLock::new(|| Mutex::new(Memory::default()));

const MAX_ASSET: u64 = 512 * 1024 * 1024;

#[derive(Debug, Clone)]
pub struct Release {
    pub version: String,
    pub assets: Vec<Asset>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Asset {
    pub name: String,
    pub url: String,
}

/// The releases read lately and the forges that stopped the requests, each for one token or for
/// the requests without one, since a forge counts them apart.
#[derive(Default)]
pub struct Memory {
    releases: HashMap<String, (Instant, Release)>,
    stopped: HashMap<String, Instant>,
}

impl Memory {
    pub fn release(&self, key: &str, now: Instant, age: Duration) -> Option<Release> {
        self.releases
            .get(key)
            .filter(|(read, _)| now.saturating_duration_since(*read) <= age)
            .map(|(_, release)| release.clone())
    }

    pub fn keep(&mut self, key: String, now: Instant, release: Release) {
        self.releases.insert(key, (now, release));
    }

    pub fn stop(&mut self, key: String, until: Instant) {
        self.stopped.insert(key, until);
    }

    /// How long the requests stay stopped, if they are.
    pub fn stopped(&self, key: &str, now: Instant) -> Option<Duration> {
        self.stopped
            .get(key)
            .and_then(|until| until.checked_duration_since(now))
            .filter(|left| !left.is_zero())
    }
}

fn remember() -> std::sync::MutexGuard<'static, Memory> {
    MEMORY
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Names what a forge counts a request against, never the token itself.
pub fn counted(address: &str, token: Option<&str>) -> String {
    let Some(token) = token else {
        return format!("{address} anonymous");
    };
    let mut hasher = DefaultHasher::new();
    token.hash(&mut hasher);
    format!("{address} {:x}", hasher.finish())
}

impl Release {
    pub fn asset(&self, name: &str) -> Option<&Asset> {
        self.assets.iter().find(|asset| asset.name == name)
    }

    pub fn asset_like(&self, name: &str) -> Option<&Asset> {
        let plain = |text: &str| {
            text.chars()
                .filter(|c| !matches!(c, '-' | '_'))
                .collect::<String>()
                .to_lowercase()
        };
        if let Some(exact) = self.asset(name) {
            return Some(exact);
        }
        let wanted = plain(name);
        let mut close = self
            .assets
            .iter()
            .filter(|asset| plain(&asset.name) == wanted);
        match (close.next(), close.next()) {
            (Some(only), None) => Some(only),
            _ => None,
        }
    }
}

/// The host and port of the API of the forge, the address the network watch tries to reach.
pub fn endpoint(provider: Provider) -> Option<(String, u16)> {
    let url = reqwest::Url::parse(&base(provider)).ok()?;
    Some((url.host_str()?.to_owned(), url.port_or_known_default()?))
}

fn base(provider: Provider) -> String {
    match provider {
        Provider::Github => {
            std::env::var("NAS_GITHUB_API").unwrap_or_else(|_| "https://api.github.com".to_owned())
        }
        Provider::Gitlab => std::env::var("NAS_GITLAB_API")
            .unwrap_or_else(|_| "https://gitlab.com/api/v4".to_owned()),
    }
}

fn client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .user_agent(concat!("nas-os/", env!("CARGO_PKG_VERSION")))
        // Release asset endpoints can redirect to the forge's download host.
        .redirect(reqwest::redirect::Policy::limited(3))
        .build()
        .map_err(|error| format!("cannot build the HTTP client: {error}"))
}

/// The token, when one is configured. See `packages::credentials`.
fn authorise(request: reqwest::RequestBuilder, token: Option<&str>) -> reqwest::RequestBuilder {
    match token {
        Some(token) => request.bearer_auth(token),
        None => request,
    }
}

fn for_forge<'a>(url: &str, token: Option<&'a str>) -> Option<&'a str> {
    let origin = |address: &str| reqwest::Url::parse(address).ok().map(|url| url.origin());
    let target = origin(url)?;
    let known = [Provider::Github, Provider::Gitlab]
        .into_iter()
        .any(|provider| origin(&base(provider)).as_ref() == Some(&target));
    known.then_some(token).flatten()
}

#[derive(Deserialize)]
struct GithubAsset {
    name: String,
    url: String,
    #[serde(default)]
    browser_download_url: Option<String>,
}

#[derive(Deserialize)]
struct GithubRelease {
    tag_name: String,
    #[serde(default)]
    assets: Vec<GithubAsset>,
}

/// Without a token the public address of an asset is used, because its downloads are not counted
/// against the requests to the API. A private repository is downloaded through the API.
fn github_assets(assets: Vec<GithubAsset>, authorised: bool) -> Vec<Asset> {
    assets
        .into_iter()
        .map(|asset| Asset {
            url: match asset.browser_download_url {
                Some(public) if !authorised && !public.is_empty() => public,
                _ => asset.url,
            },
            name: asset.name,
        })
        .collect()
}

#[derive(Default, Deserialize)]
struct GitlabAssets {
    #[serde(default)]
    links: Vec<Asset>,
}
#[derive(Deserialize)]
struct GitlabRelease {
    tag_name: String,
    #[serde(default)]
    assets: GitlabAssets,
}

pub async fn latest(
    provider: Provider,
    repository: &str,
    token: Option<&str>,
) -> Result<Release, String> {
    latest_logged(provider, repository, token, None).await
}

/// The latest release, taken from a reading of the last minutes when there is one.
pub async fn latest_recent(
    provider: Provider,
    repository: &str,
    token: Option<&str>,
) -> Result<Release, String> {
    let key = counted(&release_url(provider, repository), token);
    if let Some(release) = remember().release(&key, Instant::now(), RECENT) {
        return Ok(release);
    }
    latest(provider, repository, token).await
}

fn release_url(provider: Provider, repository: &str) -> String {
    match provider {
        Provider::Github => format!("{}/repos/{repository}/releases/latest", base(provider)),
        Provider::Gitlab => format!(
            "{}/projects/{}/releases/permalink/latest",
            base(provider),
            repository.replace('/', "%2F")
        ),
    }
}

fn seconds_since_epoch() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs())
}

/// Keeps the forge from being asked again until the limit it reached is over.
fn stop_after(status: reqwest::StatusCode, headers: &reqwest::header::HeaderMap, key: String) {
    if is_limited(status, headers) {
        let wait = wait(headers, seconds_since_epoch()).unwrap_or(UNTOLD_WAIT);
        remember().stop(key, Instant::now() + wait);
    }
}

fn still_stopped(key: &str, subject: &str, authorised: bool) -> Option<String> {
    let left = remember().stopped(key, Instant::now())?;
    Some(limited(subject, authorised, Some(left)))
}

pub async fn latest_logged(
    provider: Provider,
    repository: &str,
    token: Option<&str>,
    log: Option<&Path>,
) -> Result<Release, String> {
    if !utils::is_real(Mode::Packages) {
        return Err("package operations are disabled on this installation".to_owned());
    }
    if repository.is_empty() || repository.contains(['?', '#', ' ']) {
        return Err(format!("invalid repository: {repository}"));
    }

    let client = client()?;
    let url = release_url(provider, repository);
    let api = counted(&base(provider), token);
    if let Some(reason) = still_stopped(&api, repository, token.is_some()) {
        trace(log, &format!("NOT SENT\n{reason}")).await;
        return Err(reason);
    }

    let request = authorise(client.get(&url).timeout(CHECK_TIMEOUT), token);
    trace(
        log,
        &format!(
            "GET {url}\nAuthorization: {}",
            if token.is_some() {
                "configured"
            } else {
                "not configured"
            }
        ),
    )
    .await;
    let answer = match request.send().await {
        Ok(answer) => answer,
        Err(error) => {
            let reason = format!("cannot reach {repository}: {error}");
            trace(log, &format!("REQUEST FAILED\n{reason}")).await;
            return Err(reason);
        }
    };
    let status = answer.status();
    let headers = answer.headers().clone();
    let content_type = headers
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .unwrap_or("unknown")
        .to_owned();
    let body = match answer.bytes().await {
        Ok(body) => body,
        Err(error) => {
            let reason = format!("cannot read the answer from {repository}: {error}");
            trace(log, &format!("RESPONSE READ FAILED\n{reason}")).await;
            return Err(reason);
        }
    };
    let shown = String::from_utf8_lossy(&body[..body.len().min(32 * 1024)]);
    trace(
        log,
        &format!(
            "HTTP {}\nContent-Type: {content_type}\n\n{shown}",
            status.as_u16()
        ),
    )
    .await;
    if !status.is_success() {
        stop_after(status, &headers, api);
        return Err(describe(
            status,
            &headers,
            repository,
            "has no release",
            token.is_some(),
        ));
    }

    let (tag, assets) = match provider {
        Provider::Github => {
            let release: GithubRelease = serde_json::from_slice(&body)
                .map_err(|error| format!("unreadable answer from {repository}: {error}"))?;
            (
                release.tag_name,
                github_assets(release.assets, token.is_some()),
            )
        }
        Provider::Gitlab => {
            let release: GitlabRelease = serde_json::from_slice(&body)
                .map_err(|error| format!("unreadable answer from {repository}: {error}"))?;
            (release.tag_name, release.assets.links)
        }
    };
    let release = Release {
        version: version(&tag),
        assets,
    };
    remember().keep(counted(&url, token), Instant::now(), release.clone());
    Ok(release)
}

async fn trace(path: Option<&Path>, text: &str) {
    let Some(path) = path else { return };
    let Ok(file) = tokio::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .await
    else {
        return;
    };
    let mut writer = BufWriter::new(file);
    let _ = writer.write_all(text.as_bytes()).await;
    let _ = writer.write_all(b"\n\n").await;
    let _ = writer.flush().await;
}

/// A forge answers 429, or 403 with one of these headers, when it is the request limit that was
/// reached and not the permissions that are missing.
fn is_limited(status: reqwest::StatusCode, headers: &reqwest::header::HeaderMap) -> bool {
    let exhausted = headers
        .get("x-ratelimit-remaining")
        .is_some_and(|remaining| remaining.as_bytes() == b"0");
    status.as_u16() == 429
        || (status.as_u16() == 403
            && (exhausted || headers.contains_key(reqwest::header::RETRY_AFTER)))
}

/// Says why a forge refused a request. Whether a token went with it changes what the refusal
/// means, so the two cases never share a message.
fn describe(
    status: reqwest::StatusCode,
    headers: &reqwest::header::HeaderMap,
    subject: &str,
    absent: &str,
    authorised: bool,
) -> String {
    if is_limited(status, headers) {
        return limited(subject, authorised, wait(headers, seconds_since_epoch()));
    }
    let code = status.as_u16();
    match (code, authorised) {
        (401, true) => format!("{subject} refused the token, which is invalid or expired"),
        (403, true) => format!("the token has no permission to read {subject}"),
        (401 | 403, false) => format!("{subject} cannot be read without a token"),
        (404, true) => format!("{subject} {absent}, or the token cannot see it"),
        (404, false) => format!("{subject} {absent}, or it is private and needs a token"),
        (500..=599, _) => format!("the forge failed on {subject} ({code}), try again later"),
        _ => format!("{subject} answered {code}"),
    }
}

/// How long a forge asks to wait, from `retry-after` or from the moment its limit starts over.
fn wait(headers: &reqwest::header::HeaderMap, now: u64) -> Option<Duration> {
    let number = |name: &str| {
        headers
            .get(name)
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.trim().parse::<u64>().ok())
    };
    number("retry-after")
        .or_else(|| number("x-ratelimit-reset").map(|reset| reset.saturating_sub(now)))
        .map(Duration::from_secs)
}

fn limited(subject: &str, authorised: bool, wait: Option<Duration>) -> String {
    let when = match wait.map(|wait| wait.as_secs().div_ceil(60).max(1)) {
        Some(1) => "in 1 minute".to_owned(),
        Some(minutes) => format!("in {minutes} minutes"),
        None => "later".to_owned(),
    };
    if authorised {
        format!("the forge limit on requests stopped {subject}, try again {when}")
    } else {
        format!(
            "the forge limit on anonymous requests stopped {subject}, try again {when} or set a token"
        )
    }
}

pub fn version(tag: &str) -> String {
    tag.trim().trim_start_matches('v').to_owned()
}

pub fn is_newer(candidate: &str, installed: &str) -> bool {
    let parts = |value: &str| {
        value
            .split(['.', '-', '+'])
            .map(|piece| piece.parse::<u64>().ok())
            .collect::<Vec<_>>()
    };
    let (left, right) = (parts(candidate), parts(installed));

    for index in 0..left.len().max(right.len()) {
        let one = left.get(index).copied().flatten().unwrap_or(0);
        let other = right.get(index).copied().flatten().unwrap_or(0);
        if one != other {
            return one > other;
        }
    }
    false
}

pub async fn download(url: &str, destination: &Path, token: Option<&str>) -> Result<u64, String> {
    download_logged(url, destination, token, None).await
}

pub async fn download_logged(
    url: &str,
    destination: &Path,
    token: Option<&str>,
    log: Option<&Path>,
) -> Result<u64, String> {
    use futures_util::StreamExt;

    let client = client()?;
    let token = for_forge(url, token);
    let api = reqwest::Url::parse(url)
        .ok()
        .map(|address| counted(&address.origin().ascii_serialization(), token));
    if let Some(reason) = api
        .as_deref()
        .and_then(|key| still_stopped(key, "the package", token.is_some()))
    {
        trace(log, &format!("NOT SENT\n{reason}")).await;
        return Err(reason);
    }
    let request = authorise(
        client
            .get(url)
            .timeout(DOWNLOAD_TIMEOUT)
            .header(reqwest::header::ACCEPT, "application/octet-stream"),
        token,
    );

    trace(log, &format!("GET {url}\nAccept: application/octet-stream")).await;
    let answer = match request.send().await {
        Ok(answer) => answer,
        Err(error) => {
            let reason = format!("cannot download the package: {error}");
            trace(log, &format!("DOWNLOAD REQUEST FAILED\n{reason}")).await;
            return Err(reason);
        }
    };
    if !answer.status().is_success() {
        let status = answer.status();
        let headers = answer.headers().clone();
        let body = answer.bytes().await.unwrap_or_default();
        let shown = String::from_utf8_lossy(&body[..body.len().min(32 * 1024)]);
        trace(log, &format!("HTTP {}\n\n{shown}", status.as_u16())).await;
        if let Some(key) = api {
            stop_after(status, &headers, key);
        }
        return Err(describe(
            status,
            &headers,
            "the package",
            "is not published",
            token.is_some(),
        ));
    }

    trace(log, &format!("HTTP {}", answer.status().as_u16())).await;

    let expected = answer.content_length();
    if expected.is_some_and(|size| size > MAX_ASSET) {
        return Err("the package is larger than this launcher will fetch".to_owned());
    }

    let mut file = tokio::fs::File::create(destination)
        .await
        .map_err(|error| format!("cannot write {}: {error}", destination.display()))?;
    let mut written: u64 = 0;
    let mut stream = answer.bytes_stream();

    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|error| format!("the download stopped: {error}"))?;
        written += chunk.len() as u64;
        if written > MAX_ASSET {
            return Err("the package is larger than this launcher will fetch".to_owned());
        }
        file.write_all(&chunk)
            .await
            .map_err(|error| format!("cannot write {}: {error}", destination.display()))?;
    }

    file.flush()
        .await
        .map_err(|error| format!("cannot write {}: {error}", destination.display()))?;
    Ok(written)
}

#[cfg(test)]
#[path = "../../../tests/services/packages/forge.rs"]
mod tests;
