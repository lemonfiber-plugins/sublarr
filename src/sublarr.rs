//! Sublarr, the subtitle finder, asked through its own API with the key lemonfiber wrote for
//! this adapter.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use lemonfiber_adapter_kit::credential::{spelled_as_a_key, Holding};
use lemonfiber_adapter_kit::endpoint::Endpoint;
use lemonfiber_ports::http::{Http, Method, Request, Response};
use lemonfiber_ports::media::Kind;
use lemonfiber_ports::service::{Failure, Subtitles, Watched, Watching};
use serde::de::DeserializeOwned;
use serde::Deserialize;
use serde_json::{json, Map, Value};

/// What every failure is blamed on.
pub const SERVICE: &str = "sublarr";

/// The hours between Sublarr's scans for what lacks subtitles, written where it scans never:
/// the interval its own task list falls back to.
pub const SCAN_HOURS: u32 = 6;

/// How often a fetch asks again whether Sublarr has finished, and for how long, inside the
/// deadline the contract gives it.
pub const PACE: Pace = Pace {
    every: Duration::from_secs(1),
    within: Duration::from_secs(12),
};

const KEY_HEADER: &str = "X-Api-Key";

const CONTENT_TYPE: &str = "Content-Type";

const JSON: &str = "application/json";

const HEALTH: &str = "/api/v1/health";

const CONFIG: &str = "/api/v1/config";

const REFRESH: &str = "/api/v1/wanted/refresh";

/// The setting naming the hours between Sublarr's scans, `0` for never.
const SCAN_INTERVAL: &str = "wanted_scan_interval_hours";

/// The settings that hold Sublarr to anime alone, which watching a curator switches off.
const ANIME_ONLY: [&str; 2] = ["wanted_anime_only", "wanted_anime_movies_only"];

/// What Sublarr answers a scan asked for while one runs.
const SCANNING: u16 = 409;

const HTTP: &str = "http://";

const HTTPS: &str = "https://";

const HTTP_PORT: u16 = 80;

const HTTPS_PORT: u16 = 443;

const LONGEST_HOST: usize = 253;

/// How often to ask again whether Sublarr has finished, and for how long.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pace {
    /// The wait between two asks.
    pub every: Duration,
    /// The most it asks for.
    pub within: Duration,
}

#[derive(Deserialize)]
struct Instance {
    #[serde(default)]
    url: String,
    #[serde(default)]
    api_key: String,
}

#[derive(Deserialize)]
struct Scanned {
    #[serde(default)]
    wanted_scan_interval_hours: u32,
}

/// A client for one Sublarr, presenting the key `held` supplies on every call.
pub struct Sublarr {
    endpoint: Endpoint,
    held: Arc<dyn Holding>,
    pace: Pace,
    kept: PathBuf,
}

impl Sublarr {
    /// The Sublarr reached at `base` over `http`, asked with the key `held` supplies, the
    /// adapter keeping what Sublarr's own searching held before it held it off in `kept`.
    #[must_use]
    pub fn new(
        http: Arc<dyn Http>,
        base: impl Into<String>,
        held: Arc<dyn Holding>,
        kept: &Path,
    ) -> Self {
        Self {
            endpoint: Endpoint::new(http, base, SERVICE),
            held,
            pace: PACE,
            kept: kept.to_path_buf(),
        }
    }

    /// The same Sublarr, asked again at `pace` while it finishes a fetch.
    #[must_use]
    pub fn paced(self, pace: Pace) -> Self {
        Self { pace, ..self }
    }

    /// Whether Sublarr answers its health check, which it serves without a key.
    pub async fn answers(&self) -> bool {
        let request = Request {
            method: Method::Get,
            url: self.endpoint.url(HEALTH),
            headers: Vec::new(),
            body: None,
            pinned: None,
            deadline: None,
        };
        self.endpoint
            .send(&request)
            .await
            .is_ok_and(|response| response.is_success())
    }

    fn request(
        &self,
        method: Method,
        path: &str,
        body: Option<&Value>,
    ) -> Result<Request, Failure> {
        let key = self.held.key().map_err(|why| {
            self.endpoint
                .refused(&format!("this adapter holds no key for Sublarr: {why}"))
        })?;
        let mut headers = vec![(KEY_HEADER.to_owned(), key)];
        if body.is_some() {
            headers.push((CONTENT_TYPE.to_owned(), JSON.to_owned()));
        }
        Ok(Request {
            method,
            url: self.endpoint.url(path),
            headers,
            body: body.map(Value::to_string),
            pinned: None,
            deadline: None,
        })
    }

    async fn call(
        &self,
        method: Method,
        path: &str,
        body: Option<&Value>,
    ) -> Result<Response, Failure> {
        self.endpoint.send(&self.request(method, path, body)?).await
    }

    async fn read<T: DeserializeOwned>(&self, path: &str, what: &str) -> Result<T, Failure> {
        let response = self.call(Method::Get, path, None).await?;
        self.endpoint.decode(&response, what)
    }

    async fn write(&self, method: Method, path: &str, body: &Value) -> Result<(), Failure> {
        let response = self.call(method, path, Some(body)).await?;
        self.endpoint.expect_success(&response)
    }

    async fn written<T: DeserializeOwned>(
        &self,
        method: Method,
        path: &str,
        body: &Value,
        what: &str,
    ) -> Result<T, Failure> {
        let response = self.call(method, path, Some(body)).await?;
        self.endpoint.decode(&response, what)
    }

    /// Ask Sublarr to scan for what lacks subtitles, over what `scope` names; a scan
    /// already running is one asked for.
    async fn scan(&self, scope: &Value) -> Result<(), Failure> {
        let response = self.call(Method::Post, REFRESH, Some(scope)).await?;
        if response.status == SCANNING {
            return Ok(());
        }
        self.endpoint.expect_success(&response)
    }

    async fn instances(&self, which: Kind) -> Result<Vec<Instance>, Failure> {
        self.read(
            &format!("/api/v1/{}/instances", curator(which)),
            "the subtitle finder's curators could not be read",
        )
        .await
    }

    async fn holding(&self, watched: &Watched, url: &str) -> Result<(), Failure> {
        let instances = self.instances(watched.which).await?;
        if instances
            .first()
            .is_some_and(|first| first.url == url && first.api_key == watched.api_key)
        {
            Ok(())
        } else {
            Err(self
                .endpoint
                .refused("Sublarr does not hold what was written as the first curator it asks"))
        }
    }
}

#[async_trait]
impl Subtitles for Sublarr {
    async fn watching(&self, which: Kind) -> Result<Watching, Failure> {
        let instances = self.instances(which).await?;
        Ok(instances.first().map_or(
            Watching {
                enabled: false,
                host: String::new(),
                port: 0,
                keyed: false,
            },
            |first| {
                let (host, port) = address(&first.url).unwrap_or_default();
                Watching {
                    enabled: true,
                    host,
                    port,
                    keyed: !first.api_key.is_empty(),
                }
            },
        ))
    }

    async fn watch(&self, watched: &Watched) -> Result<(), Failure> {
        if !a_host(&watched.host) || !spelled_as_a_key(&watched.api_key) {
            return Err(self
                .endpoint
                .refused("that is not a host and key Sublarr could be pointed at"));
        }
        let scanned: Scanned = self
            .read(CONFIG, "the subtitle finder's settings could not be read")
            .await?;
        let url = format!("{HTTP}{}:{}", watched.host, watched.port);
        let section = curator(watched.which);
        let mut settings = Map::new();
        settings.insert(format!("{section}_url"), Value::from(url.clone()));
        settings.insert(
            format!("{section}_api_key"),
            Value::from(watched.api_key.clone()),
        );
        for setting in ANIME_ONLY {
            settings.insert(setting.to_owned(), Value::Bool(false));
        }
        if scanned.wanted_scan_interval_hours == 0 {
            settings.insert(SCAN_INTERVAL.to_owned(), Value::from(SCAN_HOURS));
        }
        let request = self.request(Method::Put, CONFIG, Some(&Value::Object(settings)))?;
        if let Ok(written) = self.endpoint.send(&request).await {
            self.endpoint.expect_success(&written)?;
        }
        self.holding(watched, &url).await?;
        self.scan(&json!({})).await
    }
}

const fn curator(kind: Kind) -> &'static str {
    match kind {
        Kind::Tv => "sonarr",
        Kind::Movies => "radarr",
    }
}

/// The host and port a curator's address names, the scheme's own port where it names none.
fn address(url: &str) -> Option<(String, u16)> {
    let (rest, standard) = url
        .strip_prefix(HTTP)
        .map(|rest| (rest, HTTP_PORT))
        .or_else(|| url.strip_prefix(HTTPS).map(|rest| (rest, HTTPS_PORT)))?;
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let (host, port) = match authority.rsplit_once(':') {
        Some((host, port)) if !port.contains(']') => (host, port.parse().ok()?),
        _ => (authority, standard),
    };
    if host.is_empty() {
        None
    } else {
        Some((host.to_owned(), port))
    }
}

fn a_host(host: &str) -> bool {
    if let Some(inside) = host
        .strip_prefix('[')
        .and_then(|rest| rest.strip_suffix(']'))
    {
        return inside.contains(':')
            && inside
                .bytes()
                .all(|byte| byte.is_ascii_hexdigit() || byte == b':' || byte == b'.');
    }
    (1..=LONGEST_HOST).contains(&host.len())
        && !host.starts_with(['-', '.'])
        && host
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'.')
}

mod finding;
mod library;
pub mod providers;
mod searching;
mod wanted;

#[cfg(test)]
mod testing;
#[cfg(test)]
mod tests;
