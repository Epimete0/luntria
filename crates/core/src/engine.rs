//! What Fragua does on the machine: install the engine, load a model, talk to it.
//! The work itself is in `remote/engine.py`; this side only calls it and reads its lines.

use crate::error::{Code, Error, Result};
use crate::kernel::Kernel;
use crate::plugins::Made;
use base64::{engine::general_purpose::STANDARD, Engine as _};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::time::Duration;
use tokio_util::sync::CancellationToken;

pub(crate) const PINS: &str = include_str!("../../../remote/engines.json");
const SCRIPT: &str = include_str!("../../../remote/engine.py");

/// Local builds need explicit opt-in. The path itself never leaves the client.
pub(crate) fn preview_file() -> Option<std::path::PathBuf> {
    if !cfg!(debug_assertions) {
        return None;
    }
    let path = std::path::PathBuf::from(std::env::var_os("FRAGUA_ENGINE_PREVIEW")?);
    (path.is_absolute() && path.to_str()?.ends_with(".tar.gz") && path.is_file()).then_some(path)
}

fn active_pins(preview: bool) -> String {
    let mut pins: std::collections::BTreeMap<String, [String; 3]> = serde_json::from_str(PINS).unwrap_or_default();
    pins.retain(|_, entry| entry[0] != "local" || preview);
    json!(pins).to_string()
}

#[test]
fn private_previews_require_opt_in_and_never_change_public_pins() {
    let all: Value = serde_json::from_str(PINS).unwrap();
    assert_eq!(serde_json::from_str::<Value>(&active_pins(true)).unwrap(), all);
    let public: Value = serde_json::from_str(&active_pins(false)).unwrap();
    for (key, entry) in all.as_object().unwrap() {
        if entry[0] == "local" {
            assert!(public.get(key).is_none());
        } else {
            assert_eq!(public[key], *entry);
        }
    }
}
/// Folder on the machine.
const DIR: &str = "~/fragua";
/// Lines of ours start with this; anything else the machine prints is ignored.
const MARK: &str = "@@fragua ";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Limits {
    /// Power off after this long without a message.
    pub idle_minutes: u32,
    /// Power off after this long, whatever happens.
    pub max_minutes: u32,
}

impl Limits {
    pub fn fine(&self) -> bool {
        self.idle_minutes >= 5 && self.max_minutes >= self.idle_minutes && self.max_minutes <= 720
    }
}

impl Default for Limits {
    fn default() -> Self {
        Self { idle_minutes: 20, max_minutes: 120 }
    }
}

/// The worker prepares the model and the engine concurrently. Durations overlap.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Startup {
    pub weights_seconds: f64,
    pub parts: Vec<PartTiming>,
    pub attempts: Vec<InstallTiming>,
    pub fallback: Option<String>,
    pub ready_seconds: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PartTiming {
    pub source: String,
    pub seconds: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InstallTiming {
    pub build: Option<String>,
    pub seconds: f64,
    pub engine: Option<PackageTiming>,
    pub runtime: Option<PackageTiming>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PackageTiming {
    pub source: String,
    pub archive_bytes: Option<u64>,
    pub fetch_seconds: Option<f64>,
    pub extract_seconds: Option<f64>,
    pub verify_seconds: Option<f64>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Status {
    /// `empty`, `installing`, `downloading` or `failed`; for a model `loading`, `warming` or `ready`;
    /// for a plugin `working` or `done`.
    pub stage: String,
    pub progress: Option<f32>,
    pub model: Option<String>,
    pub load_id: Option<String>,
    pub job: Option<String>,
    /// The plugin that has the machine, instead of a model, and what it is doing.
    pub plugin: Option<String>,
    pub step: Option<String>,
    pub result: Option<Made>,
    pub detail: Option<String>,
    pub gpu: Option<String>,
    pub gpu_used_mb: Option<u64>,
    pub gpu_total_mb: Option<u64>,
    pub download_seconds: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub startup: Option<Box<Startup>>,
    pub load_seconds: Option<f64>,
    /// Included in load_seconds, even if the server ultimately falls back to text.
    pub vision_seconds: Option<f64>,
    pub warm_seconds: Option<f64>,
    pub cuda_source: Option<String>,
    pub cuda_pending: bool,
    pub drive: Option<String>,
    /// The model that is loaded can see photos.
    pub sees: bool,
    #[serde(skip_serializing)]
    pub cuda: Option<crate::cache::Slot>,
    pub on_minutes: f32,
    /// Minutes until the machine powers itself off.
    pub off_in_minutes: Option<f32>,
    /// False by default for older workers. A failed guard is never repaired in place.
    pub guard_failed: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Turn {
    /// `system`, `user` or `assistant`.
    pub role: String,
    pub content: String,
    /// What came with the question, already as text.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<File>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub photos: Vec<Photo>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct File {
    pub name: String,
    pub text: String,
}

/// The photo itself is a file of `Chats`, named after its checksum.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Photo {
    pub name: String,
    pub sha256: String,
}

impl Turn {
    pub fn new(role: &str, content: impl Into<String>) -> Self {
        Self { role: role.into(), content: content.into(), files: vec![], photos: vec![] }
    }

    /// As the machine gets it: one text, and the names of the photos.
    fn message(&self) -> Value {
        let mut text = String::new();
        for f in &self.files {
            text += &format!("<file name=\"{}\">\n{}\n</file>\n\n", f.name.replace(['"', '<', '>', '\n', '\r'], " "), f.text);
        }
        let mut m = json!({ "role": self.role, "content": text + &self.content });
        if !self.photos.is_empty() {
            m["images"] = self.photos.iter().map(|p| p.sha256.as_str()).collect();
        }
        m
    }
}

/// What the model remembers of the first `turns` of a conversation that no longer fits in it.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Recap {
    pub turns: usize,
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub load_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub think: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Piece {
    /// The conversation is too long and the model is summarizing its first part. It can come several times.
    Folding,
    Summary(Recap),
    Text { text: String },
    Thought { text: String },
    Done {
        tokens: u64,
        per_second: f64,
        /// The memory of the model ran out before the answer did.
        #[serde(default)]
        full: bool,
    },
}

async fn call(k: &Kernel, f: &str, arg: &Value, cancel: &CancellationToken, mut got: impl FnMut(Value) + Send) -> Result<()> {
    // The argument travels as base64 of JSON, so no text of the user is ever read as code.
    // Never feed a truncated conversation to a worker started by an older client.
    let short = f == "chat" && arg["offset"].as_u64().unwrap_or_default() > 0;
    let arg = STANDARD.encode(arg.to_string());
    let fallback = if short { " if getattr(engine, 'SUPPORTS_OFFSETS', False) else engine.say(dict(error='full_history_required'))" } else { "" };
    // Install and start the guard in the same execution. A write error aborts before import.
    let install = if f == "guard" {
        // Serialize as data. The spawned worker must see the same pins as the control kernel.
        let pins = STANDARD.encode(active_pins(preview_file().is_some()));
        let body = STANDARD.encode(format!("ENGINE_PINS = '{pins}'\n{SCRIPT}"));
        format!("import base64\nos.makedirs(d, exist_ok=True)\nwith open(d + '/engine.py', 'wb') as script:\n    script.write(base64.b64decode({body:?}))\nsys.modules.pop('engine', None)\n")
    } else {
        String::new()
    };
    let code = format!("import os, sys\nd = os.path.expanduser({DIR:?})\n{install}d in sys.path or sys.path.insert(0, d)\nimport engine; engine.call({f:?}, {arg:?}){fallback}");
    let mut problem = None;
    k.run(&code, Duration::from_secs(180), cancel, |l| {
        if let Some(v) = l.strip_prefix(MARK).and_then(|j| serde_json::from_str::<Value>(j).ok()) {
            match v["error"].as_str() {
                Some(e) => problem = Some(e.to_string()),
                None => got(v),
            }
        }
    })
    .await?;
    problem.map_or(Ok(()), |p| {
        let code = match p.as_str() {
            "too_long" => Code::TooLong,
            "no_eyes" => Code::NoEyes,
            _ => Code::Remote,
        };
        Err(Error::new(code, p))
    })
}

/// Puts the script on the machine and starts the guard that powers it off.
pub async fn prepare(k: &Kernel, limits: &Limits, accelerator: &str, started_at: i64, repair: bool) -> Result<()> {
    let never = CancellationToken::new();
    let mut guarded = false;
    let mut options = json!(limits);
    options["accelerator"] = json!(accelerator);
    options["started_at"] = json!(started_at);
    if repair {
        options["repair"] = json!(true);
    }
    call(k, "guard", &options, &never, |v| guarded = v["guarded"] == true).await?;
    if guarded {
        return Ok(());
    }
    Err(Error::new(Code::Remote, "the automatic power-off did not start"))
}

pub async fn load(k: &Kernel, model: &crate::models::Model, drive: bool) -> Result<(Option<String>, Option<crate::cache::Slot>)> {
    let mut slot = None;
    let mut load_id = None;
    let mut request = json!(model);
    if drive {
        request["drive"] = json!(true);
    }
    call(k, "load", &request, &CancellationToken::new(), |v| {
        slot = serde_json::from_value(v["cuda"].clone()).ok();
        load_id = v["load_id"].as_str().map(str::to_owned);
    }).await?;
    Ok((load_id, slot))
}

/// Makes the folder of a job and says where it is.
pub async fn desk(k: &Kernel, job: &str) -> Result<String> {
    let mut path = None;
    call(k, "desk", &json!({ "job": job }), &CancellationToken::new(), |v| path = v["path"].as_str().map(Into::into)).await?;
    path.ok_or_else(|| Error::new(Code::Remote, "no folder"))
}

pub async fn run(k: &Kernel, job: &Value) -> Result<()> {
    call(k, "run", job, &CancellationToken::new(), |_| {}).await
}

pub async fn halt(k: &Kernel) -> Result<()> {
    call(k, "halt", &Value::Null, &CancellationToken::new(), |_| {}).await
}

pub async fn status(k: &Kernel) -> Result<Status> {
    let mut s = None;
    call(k, "status", &Value::Null, &CancellationToken::new(), |v| s = serde_json::from_value(v).ok()).await?;
    s.ok_or_else(|| Error::new(Code::Remote, "no status"))
}

fn chat_request(id: &str, turns: &[Turn], recap: Option<&Recap>, think: bool, short: bool) -> Value {
    let offset = recap.filter(|r| short && r.think == Some(think)
        && r.load_id.as_ref().is_some_and(|s| !s.is_empty())
        && turns.get(r.turns).is_some_and(|t| t.role == "user")).map_or(0, |r| r.turns);
    let messages: Vec<Value> = turns[offset..].iter().map(Turn::message).collect();
    let mut request = json!({ "id": id, "messages": messages, "summary": recap, "think": think });
    if offset > 0 {
        request["offset"] = json!(offset);
    }
    request
}

#[cfg(test)]
#[test]
fn chat_payload_size() {
    for n in [100, 500, 1000] {
        let turns = vec![Turn::new("user", "a".repeat(1000)); n + 1];
        let recap = Recap { turns: n, text: "b".repeat(300), load_id: Some("load".into()), think: Some(false) };
        let request = |think, short| chat_request("id", &turns, Some(&recap), think, short);
        let small = request(false, true);
        let all = request(false, false);
        assert_eq!(small["messages"].as_array().unwrap().len(), 1);
        assert_eq!(small["offset"], n);
        assert_eq!(request(true, true)["messages"], all["messages"]);
        assert_eq!(all["messages"].as_array().unwrap().len(), n + 1);
        let bytes = small.to_string().len();
        let full = all.to_string().len();
        println!("{n} previous turns: {full} -> {bytes} bytes");
        assert!(bytes * 50 < full);
    }
}

#[cfg(test)]
#[test]
fn a_turn_goes_with_its_files_and_the_names_of_its_photos() {
    let mut t = Turn::new("user", "what does it say?");
    assert_eq!(t.message(), json!({ "role": "user", "content": "what does it say?" }));
    assert_eq!(json!(t), json!({ "role": "user", "content": "what does it say?" }), "old chats and new ones look the same");
    t.files.push(File { name: "a\"><b.txt".into(), text: "one".into() });
    t.photos.push(Photo { name: "x.jpg".into(), sha256: "f".repeat(64) });
    assert_eq!(t.message()["content"], "<file name=\"a   b.txt\">\none\n</file>\n\nwhat does it say?");
    assert_eq!(t.message()["images"], json!(["f".repeat(64)]));
    assert_eq!(serde_json::from_value::<Turn>(json!(t)).unwrap(), t);
}

/// Leaves on the machine the photos of `request` that it does not have yet.
async fn send_photos(k: &Kernel, request: &Value, cancel: &CancellationToken, photo: &(impl Fn(&str) -> Result<Vec<u8>> + Sync)) -> Result<()> {
    let messages = request["messages"].as_array().map_or(&[][..], |m| m);
    let photos = |m: &Value| -> Vec<String> { serde_json::from_value(m["images"].clone()).unwrap_or_default() };
    let mut names: Vec<_> = messages.iter().flat_map(photos).collect();
    names.sort();
    names.dedup();
    if names.is_empty() {
        return Ok(());
    }
    let asked = messages.last().map(photos).unwrap_or_default();
    let mut said = Value::Null;
    match call(k, "photos", &json!({ "names": names }), cancel, |v| said = v).await {
        // A machine that was started by a Fragua from before the photos.
        Err(e) if e.code == Code::Remote && e.detail == "'photos'" => {}
        r => r?,
    }
    if said["sees"] != true {
        return if !asked.is_empty() { Err(Error::new(Code::NoEyes, "no_eyes")) } else { Ok(()) };
    }
    let missing: Vec<String> = serde_json::from_value(said["missing"].clone()).unwrap_or_default();
    for name in missing.iter().filter(|n| names.contains(n)) {
        let path = format!("{}/photo-{name}", said["folder"].as_str().unwrap_or_default());
        let body = match photo(name) {
            // An old one that was deleted by hand: the chat goes on without it.
            Err(_) if !asked.contains(name) => continue,
            body => body?,
        };
        tokio::select! {
            r = Box::pin(k.put(&path, &body)) => r?,
            _ = cancel.cancelled() => return Err(Error::new(Code::Cancelled, "stopped")),
        }
    }
    Ok(())
}

/// `id` names this answer, so that another connection can keep it going or end it.
/// `photo` gives a photo by its checksum.
#[allow(clippy::too_many_arguments)]
pub async fn chat(
    k: &Kernel,
    id: &str,
    turns: &[Turn],
    recap: Option<&Recap>,
    think: bool,
    cancel: &CancellationToken,
    photo: impl Fn(&str) -> Result<Vec<u8>> + Sync,
    mut on: impl FnMut(Piece) + Send,
) -> Result<()> {
    let mut request = chat_request(id, turns, recap, think, true);
    loop {
        Box::pin(send_photos(k, &request, cancel, &photo)).await?;
        let (mut done, mut started) = (false, false);
        let result = Box::pin(call(k, "chat", &request, cancel, |v| {
            started = true;
            if let Ok(p) = serde_json::from_value::<Piece>(v) {
                done |= matches!(p, Piece::Done { .. });
                on(p);
            }
        })).await;
        // A load or context change can invalidate the short form. Never replay an answer.
        if !started && !cancel.is_cancelled() && request.get("offset").is_some()
            && matches!(&result, Err(e) if e.code == Code::Remote && e.detail == "full_history_required")
        {
            request = chat_request(id, turns, recap, think, false);
            continue;
        }
        result?;
        return if done { Ok(()) } else { Err(Error::new(Code::Remote, "the answer was cut")) };
    }
}

/// Someone is still listening to this answer. Without it the machine cuts it after a minute.
pub async fn here(k: &Kernel, id: &str) -> Result<()> {
    call(k, "here", &json!({ "id": id }), &CancellationToken::new(), |_| {}).await
}

/// Ends an answer. True once the machine says that it did end.
pub async fn hush(k: &Kernel, id: &str) -> Result<bool> {
    let mut quiet = false;
    call(k, "hush", &json!({ "id": id }), &CancellationToken::new(), |v| quiet = v["quiet"] == true).await?;
    Ok(quiet)
}
