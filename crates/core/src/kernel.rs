//! Runs Python on the machine over its own Jupyter connection.
//!
//! This is the way Google documents for clients of the Colab API. Everything goes
//! through the authenticated address of the machine: no port is opened to the
//! internet and no tunnel is needed, so it works the same on a phone.

use crate::colab::Link;
use crate::error::{Code, Error, Result};
use base64::{engine::general_purpose::STANDARD, Engine as _};
use futures_util::{SinkExt, StreamExt};
use reqwest::header::CONTENT_LENGTH;
use serde_json::{json, Value};
use std::time::Duration;
use tokio_tungstenite::tungstenite::{client::IntoClientRequest, http::HeaderValue, Error as WsError, Message};
use tokio_util::sync::CancellationToken;

const TOKEN: &str = "X-Colab-Runtime-Proxy-Token";

#[derive(Clone)]
pub struct Kernel {
    http: reqwest::Client,
    link: Link,
    id: String,
    reused: bool,
    expired: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

fn proxy_error(status: u16) -> Error {
    // A stale proxy token and a missing kernel can both produce a 404.
    // Only the runtime API can confirm that billing has stopped.
    Error::new(Code::Network, format!("the machine answered HTTP {status}"))
}

impl Kernel {
    /// Opens a named session. Jupyter gives back the same one if it already exists,
    /// so a chat and a status check can each keep their own and never wait for the other.
    pub async fn open(http: &reqwest::Client, link: &Link, session: &str) -> Result<Self> {
        let r = http
            .post(format!("{}/api/sessions", link.url.trim_end_matches('/')))
            .header(TOKEN, &link.token)
            .timeout(Duration::from_secs(60))
            .json(&json!({ "path": session, "name": session, "type": "notebook", "kernel": { "name": "python3" } }))
            .send()
            .await?;
        if !r.status().is_success() {
            let status = r.status().as_u16();
            if matches!(status, 401 | 403 | 404) {
                // A session POST has not dispatched any user code, so it is safe
                // to fetch a fresh runtime token and try that operation once.
                return Err(Error::new(Code::Forbidden, format!("session proxy HTTP {status}")));
            }
            return Err(proxy_error(status));
        }
        let v: Value = r.json().await?;
        let id = v["kernel"]["id"].as_str().ok_or_else(|| Error::new(Code::Network, "session without a kernel"))?;
        Ok(Self { http: http.clone(), link: link.clone(), id: id.into(), reused: false, expired: Default::default() })
    }

    pub(crate) fn reuse(&self, link: &Link) -> Option<Self> {
        (!self.expired.load(std::sync::atomic::Ordering::Relaxed) && self.link.url == link.url
            && self.link.token == link.token && self.link.fresh())
            .then(|| Self { reused: true, ..self.clone() })
    }

    /// Leaves a file on the machine. Its folder must exist and `path` is absolute.
    pub async fn put(&self, path: &str, body: &[u8]) -> Result<()> {
        let r = self
            .http
            .put(self.address("api/contents", path)?)
            .header(TOKEN, &self.link.token)
            .timeout(Duration::from_secs(300))
            .json(&json!({ "type": "file", "format": "base64", "content": STANDARD.encode(body) }))
            .send()
            .await?;
        if r.status().is_success() { Ok(()) } else { Err(proxy_error(r.status().as_u16())) }
    }

    /// Brings a file from the machine.
    pub async fn get(&self, path: &str) -> Result<Vec<u8>> {
        self.get_limited(path, usize::MAX).await
    }

    pub(crate) async fn get_limited(&self, path: &str, limit: usize) -> Result<Vec<u8>> {
        let r = self.http.get(self.address("files", path)?).header(TOKEN, &self.link.token);
        let mut r = r.timeout(Duration::from_secs(300)).send().await?;
        if !r.status().is_success() {
            return Err(proxy_error(r.status().as_u16()));
        }
        let mut bytes = Vec::new();
        while let Some(chunk) = r.chunk().await? {
            if chunk.len() > limit - bytes.len() {
                return Err(Error::new(Code::TooBig, "file too large"));
            }
            bytes.extend_from_slice(&chunk);
        }
        Ok(bytes)
    }

    /// Jupyter sees the disk of the machine from its root, so an absolute path goes without its first slash.
    fn address(&self, service: &str, path: &str) -> Result<String> {
        let fine = |c: char| c.is_ascii_alphanumeric() || "._/-".contains(c);
        match path.strip_prefix('/') {
            Some(p) if !p.contains("..") && p.chars().all(fine) => {
                Ok(format!("{}/{service}/{p}", self.link.url.trim_end_matches('/')))
            }
            _ => Err(Error::new(Code::Remote, "the machine gave a strange path")),
        }
    }

    /// Asks the machine to drop what it is running. A request, not a certainty: whoever
    /// needs to know that it did stop has to ask (`Fragua::chat` does).
    async fn interrupt(&self) {
        let url = format!("{}/api/kernels/{}/interrupt", self.link.url.trim_end_matches('/'), self.id);
        let r = self.http.post(url).header(TOKEN, &self.link.token);
        // Google answers 411 to a POST without its length, and reqwest leaves it out when there is no body.
        let _ = r.header(CONTENT_LENGTH, 0).timeout(Duration::from_secs(5)).send().await;
    }

    /// Runs `code` and hands over each line it prints, as it comes.
    /// `quiet` is how long the machine may stay silent before giving up.
    pub async fn run(
        &self,
        code: &str,
        quiet: Duration,
        cancel: &CancellationToken,
        mut line: impl FnMut(&str) + Send,
    ) -> Result<()> {
        let base = self.link.url.trim_end_matches('/').replacen("http", "ws", 1);
        let (session, msg) = (uuid::Uuid::new_v4().to_string(), uuid::Uuid::new_v4().to_string());
        let mut req = format!("{base}/api/kernels/{}/channels?session_id={session}", self.id)
            .into_client_request()
            .map_err(|e| Error::new(Code::Network, e))?;
        let token = HeaderValue::from_str(&self.link.token).map_err(|e| Error::new(Code::BadInput, e))?;
        req.headers_mut().insert(TOKEN, token);

        let connect = tokio::time::timeout(Duration::from_secs(45), tokio_tungstenite::connect_async(req));
        let handshake = tokio::select! {
            biased;
            _ = cancel.cancelled() => return Err(Error::new(Code::Cancelled, "stopped")),
            r = Box::pin(connect) => r.map_err(|_| Error::new(Code::Timeout, "no connection"))?,
        };
        // Only retry a missing cached chat kernel before sending any Python code.
        if self.reused && matches!(&handshake, Err(WsError::Http(r)) if r.status().as_u16() == 404) {
            self.expired.store(true, std::sync::atomic::Ordering::Relaxed);
            let k = tokio::select! {
                biased;
                _ = cancel.cancelled() => return Err(Error::new(Code::Cancelled, "stopped")),
                r = Box::pin(Self::open(&self.http, &self.link, "fragua-chat")) => r?,
            };
            return Box::pin(k.run(code, quiet, cancel, line)).await;
        }
        let (mut ws, _) = handshake.map_err(|e| match e {
            WsError::Http(r) => proxy_error(r.status().as_u16()),
            e => Error::new(Code::Network, e),
        })?;

        let now = time::OffsetDateTime::now_utc()
            .format(&time::format_description::well_known::Rfc3339)
            .unwrap_or_default();
        let ask = json!({
            "channel": "shell",
            "header": { "msg_id": msg, "username": "fragua", "session": session, "date": now, "msg_type": "execute_request", "version": "5.3" },
            "parent_header": {}, "metadata": {},
            "content": { "code": code, "silent": false, "store_history": false, "user_expressions": {}, "allow_stdin": false, "stop_on_error": true }
        });
        let request = Message::text(ask.to_string());
        tokio::select! {
            biased;
            _ = cancel.cancelled() => return Err(Error::new(Code::Cancelled, "stopped")),
            r = ws.send(request) => r.map_err(|e| Error::new(Code::Network, e))?,
        }

        let mut pending = String::new();
        let (mut replied, mut idle, mut failed) = (false, false, None);
        while !(replied && idle) {
            let next = tokio::select! {
                biased;
                _ = cancel.cancelled() => {
                    self.interrupt().await;
                    return Err(Error::new(Code::Cancelled, "stopped"));
                }
                m = tokio::time::timeout(quiet, ws.next()) => m,
            };
            let text = match next {
                Err(_) => {
                    self.interrupt().await;
                    return Err(Error::new(Code::Timeout, "the machine went silent"));
                }
                Ok(None) => return Err(Error::new(Code::Network, "the connection was cut")),
                Ok(Some(Err(e))) => return Err(Error::new(Code::Network, e)),
                Ok(Some(Ok(Message::Text(t)))) => t,
                Ok(Some(Ok(_))) => continue,
            };
            let v: Value = serde_json::from_str(&text).unwrap_or_default();
            if v["parent_header"]["msg_id"] != msg.as_str() {
                continue;
            }
            let c = &v["content"];
            match v["header"]["msg_type"].as_str().unwrap_or("") {
                "stream" if c["name"] == "stdout" => {
                    pending.push_str(c["text"].as_str().unwrap_or(""));
                    while let Some(i) = pending.find('\n') {
                        line(&pending[..i]);
                        pending.drain(..=i);
                    }
                }
                "error" => {
                    failed = Some(format!("{}: {}", c["ename"].as_str().unwrap_or(""), c["evalue"].as_str().unwrap_or("")))
                }
                "execute_reply" => {
                    replied = true;
                    if c["status"] != "ok" {
                        failed.get_or_insert_with(|| "the code did not finish".into());
                    }
                }
                "status" => idle = c["execution_state"] == "idle",
                _ => {}
            }
        }
        if !pending.is_empty() {
            line(&pending);
        }
        let _ = ws.close(None).await;
        failed.map_or(Ok(()), |f| Err(Error::new(Code::Remote, f)))
    }
}
