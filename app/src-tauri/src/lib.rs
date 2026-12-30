//! Glue between the window and `fragua-core`. No logic of its own.

use fragua_core::chats::{Answered, Chat, Summary};
use fragua_core::colab::{Machine, Spec};
use fragua_core::engine::{Limits, Piece, Status, Turn};
use fragua_core::error::{Code, Error, Result};
use fragua_core::hub::Found;
use fragua_core::models::{self, Model};
use fragua_core::plugins::{self, Plugin};
use fragua_core::{spend, store, Fragua};
use serde::Serialize;
use serde_json::{Map, Value};
use std::path::PathBuf;
use std::sync::Mutex;
use tauri::{ipc::Channel, Manager, State};
use tauri_plugin_opener::OpenerExt;
use tokio_util::sync::CancellationToken;

struct App {
    fragua: Fragua,
    /// What the Stop button stops: the power-on or the answer in course.
    working: Mutex<CancellationToken>,
    /// The last result that was saved in this computer.
    saved: Mutex<Option<PathBuf>>,
}

impl App {
    fn start(&self) -> CancellationToken {
        let t = CancellationToken::new();
        *self.working.lock().unwrap_or_else(|e| e.into_inner()) = t.clone();
        t
    }
}

#[derive(Serialize)]
struct MachineView {
    name: String,
    gpu: String,
    ours: bool,
    memory: u32,
    rate: Option<spend::Rate>,
}

impl From<Machine> for MachineView {
    fn from(m: Machine) -> Self {
        let gpu = m.runtime_spec.accelerator.clone();
        Self { ours: m.ours(), memory: models::gpu_memory(&gpu), rate: spend::rate(&gpu), name: m.name, gpu }
    }
}

#[derive(Serialize)]
struct OfferView {
    spec: Spec,
    memory: u32,
    rate: Option<spend::Rate>,
}

#[derive(Serialize)]
struct Account {
    has_client: bool,
    signed_in: bool,
}

type S<'a> = State<'a, App>;

#[tauri::command]
fn account(s: S) -> Account {
    Account { has_client: s.fragua.auth.has_client(), signed_in: s.fragua.auth.signed_in() }
}

#[tauri::command]
fn import_client(s: S, json: String) -> Result<()> {
    s.fragua.auth.import_client(&json)
}

#[tauri::command]
async fn sign_in(app: tauri::AppHandle, s: S<'_>) -> Result<()> {
    let cancel = s.start();
    let login = s.fragua.auth.begin().await?;
    app.opener().open_url(&login.url, None::<&str>).map_err(|e| Error::new(Code::Storage, e))?;
    tokio::select! {
        r = s.fragua.auth.finish(login) => r,
        _ = cancel.cancelled() => Err(Error::new(Code::Cancelled, "cancelled")),
    }
}

#[tauri::command]
async fn sign_out(s: S<'_>) -> Result<()> {
    s.fragua.sign_out().await
}

#[tauri::command]
async fn offers(s: S<'_>) -> Result<Vec<OfferView>> {
    let all = s.fragua.colab.offers().await?;
    // Only what Fragua can use: graphics cards, and the plain machine for tests.
    let mut mine: Vec<_> = all
        .into_iter()
        .filter(|o| o.eligible && o.key.variant != "VARIANT_TPU" && !o.key.high_memory())
        .map(|o| OfferView {
            memory: models::gpu_memory(&o.key.accelerator),
            rate: spend::rate(&o.key.accelerator),
            spec: o.key,
        })
        .collect();
    mine.sort_by_key(|o| o.memory);
    Ok(mine)
}

#[tauri::command]
async fn machines(s: S<'_>) -> Result<Vec<MachineView>> {
    Ok(s.fragua.colab.machines().await?.into_iter().map(Into::into).collect())
}

#[tauri::command]
async fn power_on(s: S<'_>, spec: Spec, limits: Limits) -> Result<MachineView> {
    let cancel = s.start();
    Ok(s.fragua.power_on(&spec, &limits, &cancel).await?.into())
}

#[tauri::command]
async fn power_off(s: S<'_>, machine: String) -> Result<()> {
    s.fragua.power_off(&machine).await
}

#[tauri::command]
async fn status(s: S<'_>, machine: String) -> Result<Status> {
    s.fragua.status(&machine).await
}

#[tauri::command]
async fn clear_cache(s: S<'_>) -> Result<()> {
    s.fragua.clear_cache().await
}

#[tauri::command]
fn catalog(s: S) -> Result<Vec<Model>> {
    s.fragua.models.list()
}

#[tauri::command]
async fn find_models(s: S<'_>, text: String, memory: u32) -> Result<Found> {
    s.fragua.hub.find(&text, memory).await
}

#[tauri::command]
fn add_model(s: S, model: Model) -> Result<()> {
    s.fragua.models.add(model)
}

#[tauri::command]
fn forget_model(s: S, id: String) -> Result<()> {
    s.fragua.models.remove(&id)
}

#[tauri::command]
fn plugin_list() -> Vec<Plugin> {
    let mut all = plugins::list();
    for p in &mut all {
        (p.files, p.packages) = (vec![], vec![]); // the window has no use for them
    }
    all
}

/// The file comes as the raw body of the call, and the rest in its headers: JSON would make it several times bigger.
#[tauri::command]
async fn run_plugin(s: S<'_>, ask: tauri::ipc::Request<'_>) -> Result<String> {
    let bad = |e: &str| Error::new(Code::BadInput, e);
    let tauri::ipc::InvokeBody::Raw(body) = ask.body() else { return Err(bad("no file")) };
    let about = ask.headers().get("about").and_then(|h| h.to_str().ok()).ok_or_else(|| bad("no options"))?;
    let v: Value = serde_json::from_str(about).map_err(|e| Error::new(Code::BadInput, e))?;
    let word = |k: &str| v[k].as_str().unwrap_or_default();
    let options: Map<String, Value> = v["options"].as_object().cloned().unwrap_or_default();
    s.fragua.run_plugin_tracked(word("machine"), word("plugin"), word("file"), body, &options).await
}

#[derive(Serialize)]
struct Saved {
    path: PathBuf,
}

/// Brings the result of the plugin to the downloads folder. The machine can go away at any moment, so it is not asked.
#[tauri::command]
async fn save_result(app: tauri::AppHandle, s: S<'_>, machine: String, name: String, sha256: String, job: Option<String>) -> Result<Saved> {
    let status = s.fragua.status(&machine).await?;
    let made = status.result.filter(|m| m.sha256 == sha256 && job == status.job
        && job.as_ref().is_none_or(|id| m.path.split('/').any(|part| part == id)))
        .ok_or_else(|| Error::new(Code::BadInput, "job_replaced"))?;
    let body = s.fragua.bring(&machine, &made).await?;
    let folder = app.path().download_dir().map_err(|e| Error::new(Code::Storage, e))?;
    let path = plugins::save(&folder, &name, &body)?;
    *s.saved.lock().unwrap_or_else(|e| e.into_inner()) = Some(path.clone());
    Ok(Saved { path })
}

/// The last file that was saved, for the window to draw it. The window cannot ask for any other.
#[tauri::command]
fn read_saved(s: S, path: PathBuf) -> Result<tauri::ipc::Response> {
    let path = s.saved.lock().unwrap_or_else(|e| e.into_inner()).clone()
        .filter(|p| *p == path).ok_or_else(|| Error::new(Code::BadInput, "job_replaced"))?;
    Ok(tauri::ipc::Response::new(std::fs::read(path)?))
}

/// Shows that file in its folder.
#[tauri::command]
fn show_saved(app: tauri::AppHandle, s: S, path: PathBuf) -> Result<()> {
    let path = s.saved.lock().unwrap_or_else(|e| e.into_inner()).clone()
        .filter(|p| *p == path).ok_or_else(|| Error::new(Code::BadInput, "job_replaced"))?;
    app.opener().reveal_item_in_dir(path).map_err(|e| Error::new(Code::Storage, e))
}

#[tauri::command]
async fn halt(s: S<'_>, machine: String) -> Result<()> {
    s.fragua.halt(&machine).await
}

#[tauri::command]
async fn load_model(s: S<'_>, machine: String, model: String, drive: Option<bool>) -> Result<Option<String>> {
    let m = s.fragua.models.find(&model)?.ok_or_else(|| Error::new(Code::BadInput, "unknown model"))?;
    s.fragua.load_tracked(&machine, &m, drive.unwrap_or(false)).await
}

/// Answers the last turn and saves the conversation, also when it is stopped half way.
#[tauri::command]
async fn chat(s: S<'_>, machine: String, id: Option<String>, turns: Vec<Turn>, think: bool, on: Channel<Piece>) -> Result<Answered> {
    let cancel = s.start();
    s.fragua.answer(&machine, id.as_deref(), turns, think, &cancel, |p| drop(on.send(p))).await
}

/// The photo comes as the raw body of the call. It gives back its name.
#[tauri::command]
fn add_photo(s: S, ask: tauri::ipc::Request<'_>) -> Result<String> {
    let tauri::ipc::InvokeBody::Raw(body) = ask.body() else { return Err(Error::new(Code::BadInput, "no photo")) };
    s.fragua.chats.add_photo(body)
}

#[tauri::command]
fn photo(s: S, name: String) -> Result<tauri::ipc::Response> {
    Ok(tauri::ipc::Response::new(s.fragua.chats.photo(&name)?))
}

/// Links in an answer open in the browser, and only if they are web pages.
#[tauri::command]
fn open_link(app: tauri::AppHandle, url: String) -> Result<()> {
    if !url.starts_with("https://") && !url.starts_with("http://") {
        return Err(Error::new(Code::BadInput, "not a web page"));
    }
    app.opener().open_url(url, None::<&str>).map_err(|e| Error::new(Code::Storage, e))
}

#[tauri::command]
fn stop(s: S) {
    s.working.lock().unwrap_or_else(|e| e.into_inner()).cancel();
}

/// The way out when the window cannot close itself. It does not go through the window's own
/// messages, which stop working if another program closes Tauri's hidden window (`taskkill` does).
#[tauri::command]
async fn quit() {
    std::process::exit(0)
}

#[tauri::command]
fn chats(s: S) -> Result<Vec<Summary>> {
    s.fragua.chats.list()
}

#[tauri::command]
fn open_chat(s: S, id: String) -> Result<Chat> {
    s.fragua.chats.open(&id)
}

#[tauri::command]
fn rename_chat(s: S, id: String, title: String) -> Result<Vec<Summary>> {
    s.fragua.chats.rename(&id, &title)?;
    s.fragua.chats.list()
}

#[tauri::command]
fn export_chat(app: tauri::AppHandle, s: S, id: String) -> Result<Saved> {
    let folder = app.path().download_dir().map_err(|e| Error::new(Code::Storage, e))?;
    Ok(Saved { path: s.fragua.chats.export(&id, &folder)? })
}

#[tauri::command]
fn delete_chat(s: S, id: String) -> Result<()> {
    s.fragua.chats.delete(&id)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        // Two windows would each start a machine: the second launch shows the first one.
        .plugin(tauri_plugin_single_instance::init(|app, _, _| {
            if let Some(w) = app.get_webview_window("main") {
                let _ = w.unminimize();
                let _ = w.set_focus();
            }
        }))
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            let fragua = Fragua::open(&store::default_home()?)?;
            app.manage(App { fragua, working: Mutex::default(), saved: Mutex::default() });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            account, import_client, sign_in, sign_out, offers, machines, power_on, power_off, status, catalog, clear_cache,
            find_models, add_model, forget_model, plugin_list, run_plugin, save_result, read_saved, show_saved, halt,
            load_model, chat, add_photo, photo, stop, quit, chats, open_chat, delete_chat, rename_chat, export_chat, open_link
        ])
        .run(tauri::generate_context!())
        .expect("the window could not start");
}
