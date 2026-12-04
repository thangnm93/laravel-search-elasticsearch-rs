//! The Elasticsearch HTTP client: hosts, round robin, failover, timeouts, authentication, retries.
//!
//! It sends through `laravel::http::client`, the framework's HTTP client, so requests honour the application's client
//! settings and `http::client::fake()` in tests.

use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use laravel::http::client::{self, Error as HttpError, PendingRequest};
use serde_json::Value;

use crate::config::{ElasticsearchConfig, Host};
use crate::error::{Error, Result};

/// An HTTP method of the Elasticsearch REST API.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Method {
    /// `GET`
    Get,
    /// `HEAD`
    Head,
    /// `POST`
    Post,
    /// `PUT`
    Put,
    /// `DELETE`
    Delete,
}

/// A request body.
#[derive(Debug, Clone, PartialEq)]
pub enum Body {
    /// No body.
    None,
    /// A JSON document.
    Json(Value),
    /// Newline-delimited JSON, as `_bulk` takes.
    Ndjson(String),
}

/// One request to the REST API.
#[derive(Debug, Clone, PartialEq)]
pub struct Request {
    /// The operation name, for errors and logs, such as `search`.
    pub operation: &'static str,
    /// The method.
    pub method: Method,
    /// The path, already percent-encoded, starting with `/`.
    pub path: String,
    /// The query parameters.
    pub query: Vec<(String, String)>,
    /// The body.
    pub body: Body,
    /// Statuses that are not errors for this operation (PHP `client.ignore`).
    pub ignore: Vec<u16>,
}

impl Request {
    /// A request without query, body or ignored statuses.
    #[must_use]
    pub fn new(operation: &'static str, method: Method, path: impl Into<String>) -> Self {
        Self { operation, method, path: path.into(), query: Vec::new(), body: Body::None, ignore: Vec::new() }
    }

    /// Add a query parameter.
    #[must_use]
    #[allow(clippy::needless_pass_by_value, reason = "`.query(\"refresh\", true)` reads better than `&true`")]
    pub fn query(mut self, name: &str, value: impl ToString) -> Self {
        self.query.push((name.to_owned(), value.to_string()));
        self
    }

    /// Set a JSON body.
    #[must_use]
    pub fn json(mut self, body: Value) -> Self {
        self.body = Body::Json(body);
        self
    }

    /// Do not fail for these statuses.
    #[must_use]
    pub fn ignoring(mut self, statuses: &[u16]) -> Self {
        self.ignore.extend_from_slice(statuses);
        self
    }

    /// Whether resending the request cannot change the outcome.
    fn idempotent(&self) -> bool {
        matches!(self.method, Method::Get | Method::Head) || matches!(self.operation, "search" | "count" | "mget")
    }
}

/// Elasticsearch's answer: the status and the JSON body (`null` when empty).
#[derive(Debug, Clone, PartialEq)]
pub struct Reply {
    /// The HTTP status.
    pub status: u16,
    /// The body.
    pub body: Value,
}

impl Reply {
    /// Whether the status is `2xx`.
    #[must_use]
    pub const fn ok(&self) -> bool {
        self.status >= 200 && self.status < 300
    }
}

/// The client. It is `Send + Sync`; the engine shares one.
#[derive(Debug)]
pub struct ElasticClient {
    hosts: Vec<Host>,
    api_key: Option<String>,
    timeout: Duration,
    connect_timeout: Duration,
    dead_window: Duration,
    attempts: u32,
    next: AtomicUsize,
    dead: Mutex<Vec<Option<Instant>>>,
}

impl ElasticClient {
    /// A client for the configured hosts.
    #[must_use]
    pub fn new(config: &ElasticsearchConfig) -> Self {
        let hosts = if config.hosts.is_empty() { vec![Host::new("localhost")] } else { config.hosts.clone() };
        let count = hosts.len();

        Self {
            hosts,
            api_key: config.api_key.clone(),
            timeout: config.timeout,
            connect_timeout: config.connect_timeout,
            dead_window: config.dead_window,
            attempts: config.retries.max(1),
            next: AtomicUsize::new(0),
            dead: Mutex::new(vec![None; count]),
        }
    }

    /// The `Authorization` header a host gets: its own basic credentials, else the API key.
    #[must_use]
    pub fn authorization(&self, host: &Host) -> Option<String> {
        match (&host.user, &host.pass) {
            (Some(user), pass) => {
                Some(format!("Basic {}", base64(format!("{user}:{}", pass.as_deref().unwrap_or("")).as_bytes())))
            }
            _ => self.api_key.as_ref().map(|key| format!("ApiKey {key}")),
        }
    }

    /// The nodes in the order the next request tries them: rotated, nodes that failed recently last.
    fn order(&self) -> Vec<usize> {
        let count = self.hosts.len();
        let start = self.next.fetch_add(1, Ordering::Relaxed) % count;
        let now = Instant::now();
        let dead = self.dead.lock().map(|dead| dead.clone()).unwrap_or_default();
        let (mut alive, mut skipped) = (Vec::new(), Vec::new());
        for offset in 0..count {
            let index = (start + offset) % count;
            match dead.get(index).copied().flatten() {
                Some(since) if now.duration_since(since) < self.dead_window => skipped.push(index),
                _ => alive.push(index),
            }
        }
        alive.extend(skipped);
        alive
    }

    fn mark(&self, index: usize, dead: bool) {
        if let Ok(mut state) = self.dead.lock() {
            state[index] = dead.then(Instant::now);
        }
    }

    fn build(&self, host: &Host, request: &Request) -> PendingRequest {
        let mut url = format!("{}{}", host.base_url(), request.path);
        if !request.query.is_empty() {
            let query: Vec<String> =
                request.query.iter().map(|(name, value)| format!("{}={}", encode(name), encode(value))).collect();
            url.push('?');
            url.push_str(&query.join("&"));
        }
        let pending = match request.method {
            Method::Get => client::get(url),
            Method::Head => client::head(url),
            Method::Post => client::post(url),
            Method::Put => client::put(url),
            Method::Delete => client::delete(url),
        };
        let connect = self.connect_timeout;
        let mut pending = pending
            .accept_json()
            .timeout(self.timeout)
            .configure_transport(move |transport| transport.connect_timeout(connect));
        if let Some(authorization) = self.authorization(host) {
            pending = pending.header("authorization", authorization);
        }
        match &request.body {
            Body::None => pending,
            Body::Json(value) => pending.json(value.clone()),
            Body::Ndjson(text) => pending.body(text.clone(), "application/x-ndjson"),
        }
    }

    /// Send a request to the next node, failing over to the others on connection errors and retrying on `429` / `503`.
    ///
    /// # Errors
    ///
    /// [`Error::NoAliveNodes`] when no node answers, [`Error::Status`] for a status the request does not ignore.
    pub async fn send(&self, request: Request) -> Result<Reply> {
        let mut causes = Vec::new();
        let mut attempt = 0;
        loop {
            attempt += 1;
            let mut throttled = None;
            for index in self.order() {
                let host = &self.hosts[index];
                match self.build(host, &request).send().await {
                    Ok(response) => {
                        self.mark(index, false);
                        let status = response.status().as_u16();
                        let text = response.text().into_owned();
                        let body = if text.trim().is_empty() {
                            Value::Null
                        } else {
                            serde_json::from_str(&text).unwrap_or(Value::String(text))
                        };
                        let reply = Reply { status, body };
                        if matches!(status, 429 | 503) && attempt < self.attempts && !request.ignore.contains(&status) {
                            throttled = Some(reply);
                            break;
                        }
                        return Self::finish(&request, reply);
                    }
                    Err(HttpError::Connection(error)) => {
                        let timed_out = error.is_timeout();
                        causes.push(format!("{}: {error}", host.base_url()));
                        if timed_out && !request.idempotent() {
                            // The node may have run the request, so only a read is resent.
                            return Err(Error::NoAliveNodes { operation: request.operation.to_owned(), causes });
                        }
                        self.mark(index, true);
                    }
                    Err(other) => {
                        causes.push(format!("{}: {other}", host.base_url()));
                        return Err(Error::NoAliveNodes { operation: request.operation.to_owned(), causes });
                    }
                }
            }
            match throttled {
                Some(_) => {
                    tokio::time::sleep(Duration::from_millis(100 * 2u64.pow(attempt.min(6)))).await;
                }
                None => {
                    return Err(Error::NoAliveNodes { operation: request.operation.to_owned(), causes });
                }
            }
        }
    }

    fn finish(request: &Request, reply: Reply) -> Result<Reply> {
        if reply.ok() || request.ignore.contains(&reply.status) {
            return Ok(reply);
        }
        let kind = reply.body.pointer("/error/type").and_then(Value::as_str).map(str::to_owned);
        let reason = reply
            .body
            .pointer("/error/reason")
            .and_then(Value::as_str)
            .map_or_else(|| reply.body.to_string().chars().take(300).collect(), str::to_owned);

        Err(Error::Status { status: reply.status, operation: request.operation.to_owned(), kind, reason })
    }
}

/// Percent-encode a path segment or query value.
#[must_use]
pub fn encode(text: &str) -> String {
    text.bytes()
        .map(|byte| match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => char::from(byte).to_string(),
            byte => format!("%{byte:02X}"),
        })
        .collect()
}

/// Percent-encode an index expression, keeping the commas of a multi-index list and wildcards.
#[must_use]
pub fn encode_index(text: &str) -> String {
    text.split(',').map(encode).collect::<Vec<_>>().join(",")
}

fn base64(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let triple = (u32::from(chunk[0]) << 16)
            | (u32::from(*chunk.get(1).unwrap_or(&0)) << 8)
            | u32::from(*chunk.get(2).unwrap_or(&0));
        out.push(char::from(TABLE[(triple >> 18) as usize & 63]));
        out.push(char::from(TABLE[(triple >> 12) as usize & 63]));
        out.push(if chunk.len() > 1 { char::from(TABLE[(triple >> 6) as usize & 63]) } else { '=' });
        out.push(if chunk.len() > 2 { char::from(TABLE[triple as usize & 63]) } else { '=' });
    }
    out
}
