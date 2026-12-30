//! Sign-in with Google using the user's own OAuth client (type "Desktop app").
//!
//! Only one scope is asked for: Colab. The browser comes back to a port on this
//! device (loopback + PKCE), so no password or code ever passes through the app.

use crate::error::{Code, Error, Result};
use crate::store;
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::sync::Mutex;

pub const SCOPE: &str = "https://www.googleapis.com/auth/colaboratory";
const PATIENCE: Duration = Duration::from_secs(300);

#[derive(Clone, Serialize, Deserialize)]
struct Client {
    client_id: String,
    #[serde(default)]
    client_secret: String,
}

#[derive(Clone, Serialize, Deserialize)]
struct Session {
    access_token: String,
    refresh_token: String,
    /// Unix seconds.
    expires_at: u64,
}

pub struct Endpoints {
    pub authorize: String,
    pub token: String,
}

impl Default for Endpoints {
    fn default() -> Self {
        Self {
            authorize: "https://accounts.google.com/o/oauth2/v2/auth".into(),
            token: "https://oauth2.googleapis.com/token".into(),
        }
    }
}

pub struct Auth {
    dir: PathBuf,
    http: reqwest::Client,
    ends: Endpoints,
    /// Held during a refresh, so two calls never spend the same refresh token.
    session: Mutex<Option<Session>>,
}

/// A sign-in waiting for the browser.
pub struct Login {
    /// Open this in the browser.
    pub url: String,
    listener: TcpListener,
    redirect: String,
    state: String,
    verifier: String,
    client: Client,
}

fn read_secret<T: serde::de::DeserializeOwned>(path: &Path) -> Result<Option<T>> {
    let raw = match std::fs::read(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        value => value?,
    };
    let data = fragua_secrets::open(&raw)?;
    serde_json::from_slice(&data).map(Some).map_err(|_| Error::new(Code::Storage, "invalid credential file"))
}

fn write_secret(path: &Path, value: &impl Serialize) -> Result<()> {
    let data = serde_json::to_vec(value).map_err(|e| Error::new(Code::Storage, e))?;
    store::write_bytes(path, &fragua_secrets::seal(&data)?)
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

fn random() -> String {
    // Two v4 UUIDs: 244 random bits from the system.
    let (a, b) = (uuid::Uuid::new_v4(), uuid::Uuid::new_v4());
    URL_SAFE_NO_PAD.encode([a.as_bytes().as_slice(), b.as_bytes()].concat())
}

impl Auth {
    pub fn new(dir: &Path, http: reqwest::Client, ends: Endpoints) -> Self {
        Self { dir: dir.into(), http, ends, session: Mutex::new(None) }
    }

    fn client_file(&self) -> PathBuf {
        self.dir.join("client.json")
    }

    fn session_file(&self) -> PathBuf {
        self.dir.join("session.json")
    }

    pub fn has_client(&self) -> bool {
        self.client_file().exists()
    }

    pub fn signed_in(&self) -> bool {
        self.session_file().exists()
    }

    /// Takes the JSON that Google Cloud lets the user download, or the bare `client_id` and
    /// `client_secret` that other tools keep.
    pub fn import_client(&self, json: &str) -> Result<()> {
        #[derive(Deserialize)]
        struct File {
            installed: Option<Client>,
            web: Option<serde_json::Value>,
            #[serde(flatten)]
            bare: Option<Client>,
        }
        let no = |why| Error::new(Code::BadClient, why);
        let json = json.trim_start_matches('\u{feff}'); // some editors on Windows add it
        let f: File = serde_json::from_str(json).map_err(|_| no("not a client file"))?;
        match (f.installed.or(f.bare), f.web) {
            (Some(c), _) if c.client_id.ends_with(".apps.googleusercontent.com") => {
                write_secret(&self.client_file(), &c)
            }
            (_, Some(_)) => Err(no("client of type Web; it must be Desktop app")),
            _ => Err(no("not a client file")),
        }
    }

    pub async fn begin(&self) -> Result<Login> {
        let client: Client =
            read_secret(&self.client_file())?.ok_or_else(|| Error::new(Code::NoClient, "import a client first"))?;
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let redirect = format!("http://127.0.0.1:{}", listener.local_addr()?.port());
        let (state, verifier) = (random(), random());
        let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
        let url = url::Url::parse_with_params(
            &self.ends.authorize,
            [
                ("client_id", client.client_id.as_str()),
                ("redirect_uri", &redirect),
                ("response_type", "code"),
                ("scope", SCOPE),
                ("code_challenge", &challenge),
                ("code_challenge_method", "S256"),
                ("state", &state),
                ("access_type", "offline"),
                ("prompt", "consent"),
            ],
        )
        .map_err(|e| Error::new(Code::BadInput, e))?;
        Ok(Login { url: url.into(), listener, redirect, state, verifier, client })
    }

    /// Waits for the browser and keeps the session.
    pub async fn finish(&self, login: Login) -> Result<()> {
        let code = tokio::time::timeout(PATIENCE, wait_for_code(&login))
            .await
            .map_err(|_| Error::new(Code::Timeout, "nobody finished the sign-in"))??;
        let s = self
            .ask_token(&[
                ("grant_type", "authorization_code"),
                ("code", &code),
                ("redirect_uri", &login.redirect),
                ("code_verifier", &login.verifier),
                ("client_id", &login.client.client_id),
                ("client_secret", &login.client.client_secret),
            ])
            .await?;
        if !s.scope.split(' ').any(|x| x == SCOPE) {
            return Err(Error::new(Code::Forbidden, "the Colab permission was left unticked"));
        }
        let refresh = s.refresh_token.ok_or_else(|| Error::new(Code::SignedOut, "Google sent no refresh token"))?;
        self.keep(s.access_token, refresh, s.expires_in, &mut *self.session.lock().await)
    }

    pub async fn sign_out(&self) -> Result<()> {
        let mut held = self.session.lock().await;
        *held = None;
        match std::fs::remove_file(self.session_file()) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
            _ => Ok(()),
        }
    }

    pub async fn access_token(&self) -> Result<String> {
        let mut held = self.session.lock().await;
        if held.is_none() {
            *held = read_secret(&self.session_file())?;
        }
        let s = held.clone().ok_or_else(|| Error::new(Code::SignedOut, "sign in first"))?;
        if s.expires_at > now() + 60 {
            return Ok(s.access_token);
        }
        let c: Client =
            read_secret(&self.client_file())?.ok_or_else(|| Error::new(Code::NoClient, "import a client first"))?;
        let r = self
            .ask_token(&[
                ("grant_type", "refresh_token"),
                ("refresh_token", &s.refresh_token),
                ("client_id", &c.client_id),
                ("client_secret", &c.client_secret),
            ])
            .await;
        match r {
            Ok(t) => {
                let token = t.access_token.clone();
                self.keep(t.access_token, t.refresh_token.unwrap_or(s.refresh_token), t.expires_in, &mut held)?;
                Ok(token)
            }
            Err(e) => {
                if e.code == Code::SignedOut {
                    *held = None;
                    let _ = std::fs::remove_file(self.session_file());
                }
                Err(e)
            }
        }
    }

    fn keep(&self, access: String, refresh: String, secs: u64, held: &mut Option<Session>) -> Result<()> {
        let s = Session { access_token: access, refresh_token: refresh, expires_at: now() + secs };
        write_secret(&self.session_file(), &s)?;
        *held = Some(s);
        Ok(())
    }

    async fn ask_token(&self, form: &[(&str, &str)]) -> Result<TokenReply> {
        let r = self.http.post(&self.ends.token).form(form).send().await?;
        if r.status().is_success() {
            return Ok(r.json().await?);
        }
        #[derive(Deserialize, Default)]
        struct Refusal {
            #[serde(default)]
            error: String,
        }
        let why = r.json::<Refusal>().await.unwrap_or_default().error;
        let code = if why == "invalid_grant" { Code::SignedOut } else { Code::Network };
        Err(Error::new(code, format!("Google refused the sign-in: {why}")))
    }
}

#[derive(Deserialize)]
struct TokenReply {
    access_token: String,
    refresh_token: Option<String>,
    #[serde(default)]
    expires_in: u64,
    #[serde(default)]
    scope: String,
}

async fn wait_for_code(login: &Login) -> Result<String> {
    loop {
        let (mut sock, _) = login.listener.accept().await?;
        let mut buf = vec![0u8; 8192];
        let mut n = 0;
        // A browser can open a spare connection and send nothing on it.
        let read = async {
            while n < buf.len() && !buf[..n].windows(2).any(|w| w == b"\r\n") {
                match sock.read(&mut buf[n..]).await {
                    Ok(0) | Err(_) => break,
                    Ok(k) => n += k,
                }
            }
        };
        let _ = tokio::time::timeout(Duration::from_secs(5), read).await;
        let line = String::from_utf8_lossy(&buf[..n]);
        let path = line.split(' ').nth(1).unwrap_or("");
        let q: std::collections::HashMap<String, String> = url::Url::parse(&format!("http://localhost{path}"))
            .map(|u| u.query_pairs().into_owned().collect())
            .unwrap_or_default();
        // Anything without our `state` did not come from this sign-in: ignore it.
        if q.get("state") != Some(&login.state) {
            let _ = sock.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").await;
            continue;
        }
        let page = "<!doctype html><meta charset=utf-8><title>Fragua</title><body style=\"font:18px system-ui;margin:4rem\">Listo. Vuelve a Fragua. / Done. Go back to Fragua.";
        let _ = sock
            .write_all(
                format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{page}",
                    page.len()
                )
                .as_bytes(),
            )
            .await;
        return match q.get("code") {
            Some(c) => Ok(c.clone()),
            None => Err(Error::new(Code::Cancelled, q.get("error").map_or("no code", String::as_str))),
        };
    }
}
