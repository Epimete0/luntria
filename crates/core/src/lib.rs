//! Fragua: the user's own Google Colab machine, on and off with a button, with a chat on top.
//!
//! No interface and no platform code here: the desktop app, the command line and
//! (later) the phone all use this crate.

pub mod auth;
mod cache;
pub mod chats;
pub mod colab;
pub mod engine;
pub mod error;
pub mod hub;
pub mod kernel;
pub mod models;
pub mod plugins;
pub mod spend;
pub mod store;

use colab::{Colab, Link, Machine, Spec};
use engine::{Limits, Piece, Recap, Status, Turn};
use error::{Code, Error, Result};
use kernel::Kernel;
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::Mutex;
use tokio::time::sleep;
use tokio_util::sync::CancellationToken;

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

pub struct Fragua {
    home: PathBuf,
    pub auth: Arc<auth::Auth>,
    pub colab: Colab,
    pub chats: chats::Chats,
    pub models: models::Models,
    pub hub: hub::Hub,
    http: reqwest::Client,
    links: Mutex<HashMap<String, Link>>,
    cache: cache::Cache,
    last_chat: Arc<Mutex<Option<(String, Kernel)>>>,
    /// Between two signs of life of an answer. The machine cuts it after 60 s without one.
    #[doc(hidden)]
    pub ping: Duration,
    /// Between two questions to a machine that does not answer.
    #[doc(hidden)]
    pub retry: Duration,
}

/// Saved before the create request so another process can recover a crashed start
/// without inventing a new spending limit. Contains no connection credentials.
#[derive(serde::Serialize, serde::Deserialize)]
struct Lease {
    machine: String,
    limits: Limits,
    accelerator: String,
    started_at: i64,
}

/// Recheck while Jupyter is silent, within the original 4 + 20 second budget.
const RECHECK: Duration = Duration::from_secs(4);
const PATIENCE: Duration = Duration::from_secs(24);
/// How many times `retry` a machine can be silent while it works: 3 minutes.
const SILENCE: u32 = 36;

impl Fragua {
    pub fn open(home: &Path) -> Result<Self> {
        // Only in development builds: work against `dev/fake-colab.mjs`, without spending units.
        #[cfg(debug_assertions)]
        if let Ok(dev) = std::env::var("FRAGUA_DEV_SERVER") {
            let ends = auth::Endpoints { authorize: format!("{dev}/authorize"), token: format!("{dev}/token") };
            return Self::with(home, ends, Some(dev));
        }
        Self::with(home, auth::Endpoints::default(), None)
    }

    pub fn with(home: &Path, ends: auth::Endpoints, colab_base: Option<String>) -> Result<Self> {
        let http = reqwest::Client::builder()
            .user_agent(concat!("fragua/", env!("CARGO_PKG_VERSION")))
            .connect_timeout(Duration::from_secs(20))
            // A redirect could carry the tokens to another address.
            .redirect(reqwest::redirect::Policy::none())
            .build()?;
        let auth = Arc::new(auth::Auth::new(home, http.clone(), ends));
        Ok(Self {
            home: home.to_owned(),
            colab: Colab::new(http.clone(), auth.clone(), colab_base),
            chats: chats::Chats::new(home),
            models: models::Models::new(home),
            hub: hub::Hub::new()?,
            auth,
            http,
            links: Mutex::default(),
            cache: cache::Cache::new(home),
            last_chat: Arc::default(),
            ping: Duration::from_secs(15),
            retry: Duration::from_secs(5),
        })
    }

    /// The GUI and CLI use the same home. File locks are released by the OS on exit.
    fn start_lock(&self) -> Result<std::fs::File> {
        std::fs::create_dir_all(&self.home)?;
        let lock = std::fs::OpenOptions::new().read(true).write(true).create(true).truncate(false)
            .open(self.home.join("runtime.lock"))?;
        match lock.try_lock() {
            Ok(()) => Ok(lock),
            Err(std::fs::TryLockError::WouldBlock) => Err(Error::new(Code::TooManyMachines, "runtime operation in progress")),
            Err(std::fs::TryLockError::Error(e)) => Err(e.into()),
        }
    }

    pub async fn sign_out(&self) -> Result<()> {
        let _lock = self.start_lock()?;
        if self.auth.signed_in() && Box::pin(self.colab.machines()).await?.iter().any(Machine::ours) {
            return Err(Error::new(Code::TooManyMachines, "power off before signing out"));
        }
        self.auth.sign_out().await
    }

    /// Starts a machine that already knows when to power itself off.
    /// If that cannot be guaranteed, the machine is not left on.
    pub async fn power_on(&self, spec: &Spec, limits: &Limits, cancel: &CancellationToken) -> Result<Machine> {
        if !limits.fine() {
            return Err(Error::new(Code::BadInput, "limits out of range"));
        }
        let _start = self.start_lock()?;
        if !self.auth.signed_in() {
            return Err(Error::new(Code::SignedOut, "sign in first"));
        }
        let machines = tokio::select! {
            biased;
            _ = cancel.cancelled() => return Err(Error::new(Code::Cancelled, "cancelled")),
            all = Box::pin(self.colab.machines()) => all?,
        };
        if machines.iter().any(Machine::ours) {
            return Err(Error::new(Code::TooManyMachines, "another machine is already on"));
        }
        let id = format!("{}{}", colab::PREFIX, &uuid::Uuid::new_v4().simple().to_string()[..12]);
        let lease = Lease {
            machine: format!("runtimes/{id}"), accelerator: spec.accelerator.clone(), limits: limits.clone(),
            started_at: time::OffsetDateTime::now_utc().unix_timestamp(),
        };
        store::write(&self.home.join("runtime.json"), &lease)?;
        let m = Box::pin(self.colab.power_on(&id, spec, cancel)).await?;
        if let Some(link) = m.connection_info.clone().filter(Link::fresh) {
            self.links.lock().await.insert(m.name.clone(), link);
        }
        let ready = Box::pin(async {
            let k = self.kernel(&m.name, "fragua-control").await?;
            engine::prepare(&k, limits, &lease.accelerator, lease.started_at, false).await
        });
        let r = tokio::select! {
            r = ready => r,
            _ = cancel.cancelled() => Err(Error::new(Code::Cancelled, "cancelled")),
        };
        if let Err(e) = r {
            return Err(Box::pin(self.guard_failed(&m.name, e)).await);
        }
        Ok(m)
    }

    async fn guard_failed(&self, machine: &str, cause: Error) -> Error {
        self.links.lock().await.remove(machine);
        self.colab.abort_start(machine, cause).await
    }

    pub async fn power_off(&self, machine: &str) -> Result<()> {
        if !colab::is_ours(machine) {
            return Err(Error::new(Code::BadInput, "not a Fragua machine"));
        }
        self.links.lock().await.remove(machine);
        // Never wait for speculative session setup before shutting down.
        if let Ok(mut last) = self.last_chat.try_lock() {
            last.take();
        }
        Box::pin(self.colab.power_off(machine)).await
    }

    async fn kernel(&self, machine: &str, session: &str) -> Result<Kernel> {
        let mut kept = self.links.lock().await.get(machine).filter(|l| l.fresh()).cloned();
        let mut refreshed = false;
        loop {
            let link = match kept.take() {
                Some(l) => l,
                None => {
                    let l = Box::pin(self.colab.machine(machine)).await?.connection_info;
                    let l = l.ok_or_else(|| Error::new(Code::Network, "the machine has no address yet"))?;
                    self.links.lock().await.insert(machine.into(), l.clone());
                    l
                }
            };
            let result = if session == "fragua-chat" {
                Box::pin(Self::chat_session(&self.last_chat, &self.http, machine, &link)).await
            } else {
                Box::pin(Kernel::open(&self.http, &link, session)).await
            };
            let Err(e) = result else { return result };
            self.links.lock().await.remove(machine);
            if e.code != Code::Forbidden {
                return Err(e);
            }
            if refreshed {
                return Err(Error::new(Code::Network, e.detail));
            }
            refreshed = true;
        }
    }

    async fn chat_session(
        slot: &Mutex<Option<(String, Kernel)>>, http: &reqwest::Client, machine: &str, link: &Link,
    ) -> Result<Kernel> {
        // Serialize creation only. Neither a live chat nor the control session holds this lock.
        let mut last = slot.lock().await;
        if let Some((name, k)) = last.as_ref() {
            if let Some(cached) = k.reuse(link).filter(|_| name == machine) {
                return Ok(cached);
            }
        }
        let k = Box::pin(Kernel::open(http, link, "fragua-chat")).await?;
        *last = Some((machine.to_owned(), k.clone()));
        Ok(k)
    }

    /// Waits for something short that was asked to the machine.
    /// One that powered itself off does not refuse, it goes silent: then Google says if it is there.
    async fn brief<T>(&self, machine: &str, ask: impl Future<Output = Result<T>>) -> Result<T> {
        let reply = async {
            let r = ask.await;
            if r.as_ref().is_err_and(|e| matches!(e.code, Code::Network | Code::Timeout)) {
                self.colab.machine(machine).await?;
            }
            r
        };
        // The first lookup may race with deletion. Keep polling without restarting
        // the original request or holding up a reply while a lookup is in flight.
        let watch = async {
            loop {
                sleep(RECHECK).await;
                if let Err(e) = self.colab.machine(machine).await {
                    break e;
                }
            }
        };
        let r = tokio::select! {
            r = Box::pin(reply) => r,
            e = Box::pin(watch) => Err(e),
            _ = sleep(PATIENCE) => Err(Error::new(Code::Timeout, "the machine is silent")),
        };
        if r.as_ref().is_err_and(|e| matches!(e.code, Code::Network | Code::Timeout | Code::MachineGone)) {
            self.links.lock().await.remove(machine);
        }
        r
    }

    pub async fn clear_cache(&self) -> Result<()> {
        self.cache.complete().await;
        self.cache.clear()
    }

    pub async fn status(&self, machine: &str) -> Result<Status> {
        let ask = || async {
            let k = self.kernel(machine, "fragua-control").await?;
            let status = engine::status(&k).await?;
            if status.stage == "ready" && !status.guard_failed && status.off_in_minutes.is_some() && colab::is_ours(machine) {
                if let Some(slot) = &status.cuda {
                    self.cache.save(k, slot);
                }
            }
            Ok(status)
        };
        let status = self.brief(machine, Box::pin(ask())).await;
        if colab::is_ours(machine) && status.as_ref().is_ok_and(|s| s.guard_failed) {
            let e = Error::new(Code::MachineGone, "automatic power-off failed, machine shut down");
            return Err(Box::pin(self.guard_failed(machine, e)).await);
        }
        // Fragua can die before uploading the script or between uploading it and starting the guard.
        // Never install it on a user's notebook, because it would power that machine off.
        let missing = match &status {
            Ok(s) => s.off_in_minutes.is_none(),
            Err(e) => e.code == Code::Remote && e.detail.contains("No module named 'engine'"),
        };
        if !missing || !colab::is_ours(machine) {
            return status;
        }
        // A separate client may still be preparing the guard. Do not compete with it.
        let _lock = match self.start_lock() {
            Ok(lock) => lock,
            Err(e) if e.code == Code::TooManyMachines => return Err(Error::new(Code::Network, e.detail)),
            Err(e) => return Err(Box::pin(self.guard_failed(machine, e)).await),
        };
        let repair = async {
            let lease = store::read::<Lease>(&self.home.join("runtime.json"))?
                .filter(|l| l.machine == machine && l.limits.fine())
                .ok_or_else(|| Error::new(Code::Remote, "missing original spending limit"))?;
            let elapsed = time::OffsetDateTime::now_utc().unix_timestamp().saturating_sub(lease.started_at);
            if elapsed < 0 || elapsed >= i64::from(lease.limits.max_minutes) * 60 {
                return Err(Error::new(Code::Remote, "original spending limit expired"));
            }
            let k = self.kernel(machine, "fragua-control").await?;
            engine::prepare(&k, &lease.limits, &lease.accelerator, lease.started_at, true).await
        };
        // Cleanup must outlive the timeout of the repair itself.
        if let Err(e) = self.brief(machine, Box::pin(repair)).await {
            return Err(Box::pin(self.guard_failed(machine, e)).await);
        }
        let confirmed = self.brief(machine, Box::pin(ask())).await;
        if confirmed.as_ref().is_ok_and(|s| s.guard_failed || s.off_in_minutes.is_none()) {
            let e = Error::new(Code::MachineGone, "automatic power-off could not be verified, machine shut down");
            return Err(Box::pin(self.guard_failed(machine, e)).await);
        }
        confirmed
    }

    /// `status` for whoever waits for a long job. The machine works on its own and has its power-off, so a lost
    /// answer does not mean that the job failed: `lost` hears of it and the question is repeated.
    /// A machine that Google no longer knows ends the wait at once.
    pub async fn status_in_course(&self, machine: &str, mut lost: impl FnMut(&Error) + Send) -> Result<Status> {
        // Include the first request in the budget. Never cancel a status check
        // in flight: it may be repairing the guard or confirming shutdown.
        let deadline = Instant::now() + self.retry * SILENCE;
        loop {
            match Box::pin(self.status(machine)).await {
                Err(e) if matches!(e.code, Code::Network | Code::Timeout)
                    && deadline.saturating_duration_since(Instant::now()) > self.retry => {
                    lost(&e);
                    sleep(self.retry).await;
                    if Instant::now() >= deadline {
                        return Err(e);
                    }
                }
                r => return r,
            }
        }
    }

    pub async fn load(&self, machine: &str, model: &models::Model) -> Result<()> {
        self.load_with_drive(machine, model, false).await
    }

    /// Optional grace period for short-lived clients. Never extend the remote guard.
    /// A missing cache or a slow transfer must not invalidate a working model.
    pub async fn wait_for_cache(&self, machine: &str, ready: &Status) -> Result<()> {
        let remaining = |s: &Status| Duration::from_secs_f32(
            (s.off_in_minutes.unwrap_or(0.0) * 60.0 - 5.0).clamp(0.0, 60.0)
        );
        let mut deadline = Instant::now() + remaining(ready);
        let mut pending = ready.cuda_pending;
        while pending {
            // Do not cancel status mid-repair. Budget a full status request before starting it.
            if deadline.saturating_duration_since(Instant::now()) < PATIENCE + Duration::from_secs(1) {
                return Ok(());
            }
            sleep(Duration::from_secs(1)).await;
            let s = match Box::pin(self.status(machine)).await {
                Ok(s) => s,
                Err(e) if matches!(e.code, Code::Network | Code::Timeout) => continue,
                Err(e) => return Err(e),
            };
            if s.stage != "ready" || s.load_id != ready.load_id || s.model != ready.model {
                return Err(Error::new(Code::Remote, "the model changed while waiting for the cache"));
            }
            deadline = deadline.min(Instant::now() + remaining(&s));
            pending = s.cuda_pending;
        }
        let left = deadline.saturating_duration_since(Instant::now());
        let _ = tokio::time::timeout(left, self.cache.complete()).await;
        Ok(())
    }

    pub async fn load_with_drive(&self, machine: &str, model: &models::Model, drive: bool) -> Result<()> {
        self.load_tracked(machine, model, drive).await.map(drop)
    }

    pub async fn load_tracked(&self, machine: &str, model: &models::Model, drive: bool) -> Result<Option<String>> {
        let k = Box::pin(self.kernel(machine, "fragua-control")).await?;
        let (load_id, slot) = Box::pin(engine::load(&k, model, drive)).await?;
        if let Some(slot) = slot {
            if colab::is_ours(machine) {
                self.cache.restore(k, slot);
            }
        }
        // Prepare the chat kernel once, during the download. No idle polling or synthetic messages.
        let link = self.links.lock().await.get(machine).filter(|l| l.fresh()).cloned();
        if let Some(link) = link.filter(|_| colab::is_ours(machine)) {
            let (slot, http, name) = (self.last_chat.clone(), self.http.clone(), machine.to_owned());
            tokio::spawn(async move {
                let open = Self::chat_session(&slot, &http, &name, &link);
                let _ = tokio::time::timeout(Duration::from_secs(10), open).await;
            });
        }
        Ok(load_id)
    }

    /// Starts a plugin with a file of the user. It takes the place of the model that was loaded.
    /// How it goes is in `status`.
    pub async fn run_plugin(&self, machine: &str, id: &str, file: &str, body: &[u8], options: &Map<String, Value>) -> Result<()> {
        self.run_plugin_tracked(machine, id, file, body, options).await.map(drop)
    }

    pub async fn run_plugin_tracked(&self, machine: &str, id: &str, file: &str, body: &[u8], options: &Map<String, Value>) -> Result<String> {
        let (plugin, program) = plugins::find(id)?;
        let input = format!("input.{}", plugin.ending(file)?);
        let options = plugin.options(options)?;
        if body.is_empty() || body.len() > plugins::BIGGEST {
            return Err(Error::new(Code::TooBig, format!("{} MB", plugins::BIGGEST / 1_000_000)));
        }
        let k = Box::pin(self.kernel(machine, "fragua-control")).await?;
        let job = uuid::Uuid::new_v4().to_string();
        let desk = Box::pin(engine::desk(&k, &job)).await?;
        Box::pin(k.put(&format!("{desk}/in/{input}"), body)).await?;
        let ask = json!({ "job": job, "plugin": plugin, "program": program, "input": input, "options": options });
        Box::pin(engine::run(&k, &ask)).await?;
        Ok(job)
    }

    /// Brings what a plugin made, and checks that it is whole.
    pub async fn bring(&self, machine: &str, made: &plugins::Made) -> Result<Vec<u8>> {
        let expected = usize::try_from(made.bytes).map_err(|_| Error::new(Code::TooBig, "result too large"))?;
        let mut last = Error::new(Code::Network, "the result did not come");
        for _ in 0..3 {
            let k = Box::pin(self.kernel(machine, "fragua-control")).await?;
            match Box::pin(k.get_limited(&made.path, expected)).await {
                Ok(b) if b.len() == expected && hex(&Sha256::digest(&b)) == made.sha256 => return Ok(b),
                Ok(_) => last = Error::new(Code::Network, "the result came with changes"),
                Err(e) if matches!(e.code, Code::Remote | Code::TooBig) => return Err(e),
                Err(e) => {
                    self.links.lock().await.remove(machine);
                    last = e;
                }
            }
        }
        Err(last)
    }

    /// Drops the model or the plugin, and leaves the machine on.
    pub async fn halt(&self, machine: &str) -> Result<()> {
        let k = Box::pin(self.kernel(machine, "fragua-control")).await?;
        Box::pin(engine::halt(&k)).await
    }

    /// Answers the last turn of a conversation and saves it, also when only a part of the answer came.
    pub async fn answer(
        &self,
        machine: &str,
        id: Option<&str>,
        turns: Vec<Turn>,
        think: bool,
        cancel: &CancellationToken,
        mut on: impl FnMut(Piece) + Send,
    ) -> Result<chats::Answered> {
        let (mut text, mut recap) = (String::new(), self.chats.recap(id, &turns));
        let before = recap.clone();
        let mut saved_id = id.map(str::to_owned);
        let mut last_save = Instant::now();
        let r = Box::pin(self.chat(machine, &turns, before.as_ref(), think, cancel, |p| {
            match &p {
                Piece::Text { text: more } => text.push_str(more),
                Piece::Summary(new) => recap = Some(new.clone()),
                _ => {}
            }
            on(p);
            if last_save.elapsed() >= Duration::from_secs(5) && !text.trim().is_empty() {
                last_save = Instant::now();
                let mut partial = turns.clone();
                partial.push(Turn::new("assistant", text.clone()));
                if let Ok(c) = self.chats.persist(saved_id.as_deref(), partial, recap.clone(), true) {
                    saved_id = Some(c.id);
                }
            }
        }))
        .await;
        self.chats.save_answer(saved_id.as_deref(), turns, recap, text, r)
    }

    /// The answer alone. However it ends, the machine is not left writing for nobody.
    pub async fn chat(
        &self,
        machine: &str,
        turns: &[Turn],
        recap: Option<&Recap>,
        think: bool,
        cancel: &CancellationToken,
        on: impl FnMut(Piece) + Send,
    ) -> Result<()> {
        let id = uuid::Uuid::new_v4().to_string();
        let talk = Box::pin(async {
            let k = tokio::select! {
                k = self.kernel(machine, "fragua-chat") => k?,
                _ = cancel.cancelled() => return Err(Error::new(Code::Cancelled, "cancelled")),
            };
            let reply = engine::chat(&k, &id, turns, recap, think, cancel, |name| self.chats.photo(name), on).await;
            if reply.is_err() {
                self.last_chat.lock().await.take();
            }
            reply
        });
        let e = tokio::select! {
            r = talk => match r {
                Err(e) if !matches!(e.code, Code::Remote | Code::TooLong | Code::NoEyes | Code::MachineGone) => e,
                ended => return ended,
            },
            gone = self.listen(machine, &id) => return Err(gone),
        };
        let hush = Box::pin(async { engine::hush(&self.kernel(machine, "fragua-control").await?, &id).await });
        match self.brief(machine, hush).await {
            Err(gone) if gone.code == Code::MachineGone => Err(gone),
            Ok(true) => Err(e),
            _ if e.code == Code::Cancelled => Err(Error::new(Code::NotStopped, "the machine did not confirm")),
            _ => Err(e),
        }
    }

    /// Tells the machine now and then that someone listens to this answer. Ends only if the machine is gone.
    async fn listen(&self, machine: &str, id: &str) -> Error {
        loop {
            tokio::time::sleep(self.ping).await;
            let said = Box::pin(async { engine::here(&self.kernel(machine, "fragua-control").await?, id).await });
            match self.brief(machine, said).await {
                Err(e) if e.code == Code::MachineGone => return e,
                _ => {} // a hiccup of the connection: the next one will tell
            }
        }
    }
}
