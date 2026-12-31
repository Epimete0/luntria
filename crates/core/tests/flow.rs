//! The whole path against a pretend Google: sign-in, power, kernel, chat. Spends nothing.

use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Form, Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use base64::{engine::general_purpose::STANDARD, Engine as _};
use fragua_core::chats::Answered;
use fragua_core::colab::Spec;
use fragua_core::engine::{Limits, Piece, Recap, Turn};
use fragua_core::error::{Code, Error};
use fragua_core::{auth::Endpoints, Fragua};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio_util::sync::CancellationToken;

#[derive(Default)]
struct World {
    base: String,
    scope: Option<String>,
    refused: bool,
    refreshes: u32,
    executions: usize,
    create_error: Option<Value>,
    no_guard: bool,
    guard_failed: bool,
    guard: Option<Value>,
    hang: bool,
    on: Vec<String>,
    broken_list: bool,
    created: usize,
    delete_failures: usize,
    ignored_deletes: usize,
    delete_calls: usize,
    proxy_failures: usize,
    interrupts: u32,
    /// Has nothing of ours: Fragua died before it put its guard.
    bare: bool,
    /// The script was uploaded but the guard has not started yet.
    missing_timer: bool,
    /// Did not confirm that it stopped.
    deaf: bool,
    /// Powered itself off: Google no longer knows it and its address never answers.
    dead: bool,
    /// During shutdown the runtime can still appear in the API after Jupyter is silent.
    stale_checks: u32,
    /// What the control session was told, in order.
    told: Vec<&'static str>,
    thinks: Option<bool>,
    /// Files on the machine, by their path, and the last plugin it was asked to run.
    disk: HashMap<String, Vec<u8>>,
    cuda: Option<Value>,
    sessions: usize,
    cancel_handshake: Option<CancellationToken>,
    session_delay: Duration,
    /// How many more times Google's proxy fails before the machine answers.
    drops: u32,
    ran: Option<Value>,
    /// The summary that came with the last question.
    recalled: Value,
    /// The conversation no longer fits.
    long: bool,
    /// Answers half and then something fails.
    halves: bool,
    chat_lengths: Vec<usize>,
    /// The machine began with a Fragua from before the photos.
    old: bool,
    blind: bool,
    /// The last question, as it came.
    asked: Value,
}
type W = Arc<Mutex<World>>;

async fn token(State(w): State<W>, Form(f): Form<HashMap<String, String>>) -> Response {
    let mut w = w.lock().unwrap();
    if w.refused {
        return (StatusCode::BAD_REQUEST, Json(json!({"error": "invalid_grant"}))).into_response();
    }
    if f["grant_type"] == "refresh_token" {
        assert_eq!(f["refresh_token"], "refresh-1");
        w.refreshes += 1;
        return Json(json!({"access_token": "access", "expires_in": 3600})).into_response();
    }
    assert!(f["code_verifier"].len() >= 43);
    let scope = w.scope.clone().unwrap_or_else(|| fragua_core::auth::SCOPE.into());
    // Expires at once, so the next call has to refresh.
    Json(json!({"access_token": "old", "refresh_token": "refresh-1", "expires_in": 0, "scope": scope})).into_response()
}

fn machine(w: &World, id: &str) -> Value {
    json!({"name": format!("runtimes/{id}"),
        "runtimeSpec": {"variant": "VARIANT_GPU", "accelerator": "T4", "shape": "SHAPE_STANDARD"},
        "connectionInfo": {"url": w.base, "token": "machine-token", "expireTime": "2099-01-01T00:00:00Z"}})
}

async fn create(State(w): State<W>, h: HeaderMap, Query(q): Query<HashMap<String, String>>) -> Json<Value> {
    assert_eq!(h["authorization"], "Bearer access");
    let mut w = w.lock().unwrap();
    w.created += 1;
    if let Some(e) = &w.create_error {
        return Json(json!({"name": "operations/1", "done": true, "error": e}));
    }
    w.on.push(q["runtimeId"].clone());
    Json(json!({"name": "operations/1", "done": false}))
}

async fn channels(State(w): State<W>, h: HeaderMap, up: WebSocketUpgrade) -> Response {
    assert_eq!(h["x-colab-runtime-proxy-token"], "machine-token");
    let stop = w.lock().unwrap().cancel_handshake.take();
    if let Some(stop) = stop {
        stop.cancel();
        std::future::pending::<()>().await;
    }
    up.on_upgrade(move |s| kernel(s, w))
}

async fn session(State(w): State<W>) -> Response {
    let delay = w.lock().unwrap().session_delay;
    if !delay.is_zero() {
        tokio::time::sleep(delay).await;
    }
    {
        let mut w = w.lock().unwrap();
        w.sessions += 1;
        if w.proxy_failures > 0 {
            w.proxy_failures -= 1;
            return StatusCode::NOT_FOUND.into_response();
        }
        if w.drops > 0 {
            w.drops -= 1;
            return StatusCode::BAD_GATEWAY.into_response();
        }
    }
    if w.lock().unwrap().dead {
        std::future::pending::<()>().await;
    }
    Json(json!({"kernel": {"id": "k1"}})).into_response()
}

/// Google refuses a POST that does not say its length, also an empty one.
async fn interrupt(State(w): State<W>, h: HeaderMap) -> StatusCode {
    if !h.contains_key("content-length") {
        return StatusCode::LENGTH_REQUIRED;
    }
    w.lock().unwrap().interrupts += 1;
    StatusCode::NO_CONTENT
}

async fn put(State(w): State<W>, h: HeaderMap, Path(path): Path<String>, Json(v): Json<Value>) -> StatusCode {
    assert_eq!((&h["x-colab-runtime-proxy-token"], &v["type"], &v["format"]), (&"machine-token".parse().unwrap(), &json!("file"), &json!("base64")));
    w.lock().unwrap().disk.insert(path, STANDARD.decode(v["content"].as_str().unwrap()).unwrap());
    StatusCode::CREATED
}

async fn file(State(w): State<W>, h: HeaderMap, Path(path): Path<String>) -> Response {
    assert_eq!(h["x-colab-runtime-proxy-token"], "machine-token");
    match w.lock().unwrap().disk.get(&path) {
        Some(b) => b.clone().into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

/// What the call carries, from the code that was sent.
fn arg(code: &str, name: &str) -> Value {
    let a = code.split(&format!("\"{name}\", \"")).nth(1).and_then(|s| s.split('"').next()).unwrap();
    serde_json::from_slice(&STANDARD.decode(a).unwrap()).unwrap()
}

/// Answers like the script on the machine would, without running anything.
async fn kernel(mut s: WebSocket, w: W) {
    let Some(Ok(Message::Text(t))) = s.recv().await else { return };
    let ask: Value = serde_json::from_str(&t).unwrap();
    let code = ask["content"]["code"].as_str().unwrap();
    w.lock().unwrap().executions += 1;
    let (hang, no_guard) = { let w = w.lock().unwrap(); (w.hang, w.no_guard) };
    let bare = w.lock().unwrap().bare && code.contains("\"status\"");
    let out: Vec<String> = if code.contains("\"guard\"") {
        let mut w = w.lock().unwrap();
        assert!(code.contains("script.write(base64.b64decode("));
        w.guard = Some(arg(code, "guard"));
        w.bare = false;
        w.missing_timer = no_guard;
        vec![format!("@@fragua {{\"guarded\": {}}}\n", !no_guard)]
    } else if code.contains("\"hush\"") {
        let mut w = w.lock().unwrap();
        w.told.push("hush");
        vec![format!("@@fragua {{\"quiet\": {}}}\n", !w.deaf)]
    } else if code.contains("\"here\"") {
        w.lock().unwrap().told.push("here");
        vec!["@@fragua {\"here\": true}\n".into()]
    } else if code.contains("\"desk\"") {
        vec![format!("@@fragua {{\"path\": \"/root/fragua/jobs/{}\"}}\n", arg(code, "desk")["job"].as_str().unwrap())]
    } else if code.contains("\"run\"") {
        w.lock().unwrap().ran = Some(arg(code, "run"));
        vec!["@@fragua {\"running\": true}\n".into()]
    } else if code.contains("\"load\"") {
        let response = json!({"loading": true, "load_id":"load-1", "cuda": w.lock().unwrap().cuda});
        vec![format!("@@fragua {response}\n")]
    } else if code.contains("\"status\"") {
        let left = (!w.lock().unwrap().missing_timer).then_some(19);
        let w = w.lock().unwrap();
        let status = json!({"stage": "ready", "on_minutes": 1, "off_in_minutes": left, "cuda": w.cuda, "guard_failed": w.guard_failed});
        vec![format!("@@fragua {status}\n")]
    } else if code.contains("\"photos\"") {
        let w = w.lock().unwrap();
        let names = arg(code, "photos")["names"].clone();
        let missing: Vec<_> = names.as_array().unwrap().iter()
            .filter(|n| !w.disk.contains_key(&format!("root/fragua/photo-{}", n.as_str().unwrap()))).collect();
        let said = if w.old { json!({"error": "'photos'"}) } else { json!({"folder": "/root/fragua", "sees": !w.blind, "missing": missing}) };
        vec![format!("@@fragua {said}\n")]
    } else if code.contains("\"chat\"") {
        let (mut w, mut ask) = (w.lock().unwrap(), arg(code, "chat"));
        w.thinks = ask["think"].as_bool();
        w.chat_lengths.push(ask["messages"].as_array().unwrap().len());
        w.recalled = ask["summary"].take();
        w.asked = ask["messages"].clone();
        if ask.get("offset").is_some() {
            let text = if w.halves { "@@fragua {\"kind\":\"text\",\"text\":\"first\"}\n" } else { "" };
            vec![format!("{text}@@fragua {{\"error\":\"full_history_required\"}}\n")]
        } else if w.halves {
            vec!["@@fragua {\"kind\":\"text\",\"text\":\"half\"}\n@@fragua {\"error\":\"cut\"}\n".into()]
        } else if w.long {
            vec!["@@fragua {\"kind\":\"folding\"}\n@@fragua {\"kind\":\"summary\",\"turns\":2,\"text\":\"S\"}\n".into(),
                 "@@fragua {\"kind\":\"text\",\"text\":\"ok\"}\n@@fragua {\"kind\":\"done\",\"tokens\":1,\"per_second\":1,\"full\":true}\n".into()]
        } else {
            // One line cut in two messages, and noise that is not ours.
            vec!["ruido\n@@fragua {\"kind\":\"thought\",\"text\":\"mm\"}\n@@fragua {\"kind\":\"te".into(),
             "xt\",\"text\":\"ñandú 🐦\"}\n".into(),
             "@@fragua {\"kind\":\"done\",\"tokens\":3,\"per_second\":9.5}\n".into()]
        }
    } else {
        vec![]
    };
    let msg = |kind: &str, parent: &Value, content: Value| {
        Message::text(json!({"header": {"msg_type": kind}, "parent_header": parent, "content": content}).to_string())
    };
    let mine = &ask["header"];
    // From another client of the same kernel: must be ignored.
    let _ = s.send(msg("stream", &json!({"msg_id": "x"}), json!({"name": "stdout", "text": "@@fragua {\"error\":\"no\"}\n"}))).await;
    for o in out {
        let _ = s.send(msg("stream", mine, json!({"name": "stdout", "text": o}))).await;
    }
    if bare {
        let e = json!({"ename": "ModuleNotFoundError", "evalue": "No module named 'engine'"});
        let _ = s.send(msg("error", mine, e)).await;
    }
    if hang && code.contains("\"chat\"") {
        while s.recv().await.is_some_and(|m| m.is_ok()) {}
        return;
    }
    let _ = s.send(msg("execute_reply", mine, json!({"status": "ok"}))).await;
    let _ = s.send(msg("status", mine, json!({"execution_state": "idle"}))).await;
}

async fn world() -> (W, Arc<Fragua>, tempfile::TempDir) {
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", l.local_addr().unwrap());
    let w: W = Arc::new(Mutex::new(World { base: base.clone(), ..Default::default() }));
    let app = Router::new()
        .route("/token", post(token))
        .route("/v1beta/runtimes", post(create).get(|State(w): State<W>| async move {
            let w = w.lock().unwrap();
            if w.broken_list {
                return "not JSON".into_response();
            }
            let runtimes: Vec<_> = w.on.iter().map(|id| machine(&w, id)).collect();
            Json(json!({ "runtimes": runtimes })).into_response()
        }))
        .route("/v1beta/operations/{id}", get(|| async { Json(json!({"name": "operations/1", "done": true, "response": {}})) }))
        .route(
            "/v1beta/runtimes/{id}",
            get(|State(w): State<W>, Path(id): Path<String>| async move {
                let mut w = w.lock().unwrap();
                if w.dead && w.stale_checks == 0 {
                    return (StatusCode::NOT_FOUND, Json(json!({"error": {"code": 404, "message": "gone"}})));
                }
                if w.dead {
                    w.stale_checks -= 1;
                }
                (StatusCode::OK, Json(machine(&w, &id)))
            })
            .delete(
                |State(w): State<W>, Path(id): Path<String>| async move {
                    let mut w = w.lock().unwrap();
                    w.delete_calls += 1;
                    if w.ignored_deletes > 0 {
                        w.ignored_deletes -= 1;
                        return StatusCode::ACCEPTED;
                    }
                    if w.delete_failures > 0 {
                        w.delete_failures -= 1;
                        return StatusCode::SERVICE_UNAVAILABLE;
                    }
                    w.on.retain(|x| *x != id);
                    StatusCode::NO_CONTENT
                },
            ),
        )
        .route("/api/sessions", post(session))
        .route("/api/kernels/k1/channels", get(channels))
        .route("/api/kernels/k1/interrupt", post(interrupt))
        .route("/api/contents/{*path}", axum::routing::put(put).layer(axum::extract::DefaultBodyLimit::max(50_000_000)))
        .route("/files/{*path}", get(file))
        .route("/api/models", get(|Query(q): Query<HashMap<String, String>>| async move {
            assert_eq!((q["search"].as_str(), q["filter"].as_str()), ("qwen 9b", "gguf"));
            Json(json!([{"id": "a/qwen", "downloads": 5, "likes": 1}, {"id": "b/qwen"}]))
        }))
        .route("/api/models/{owner}/{repo}", get(|Path((owner, repo)): Path<(String, String)>| async move {
            let file = |n: &str, gb: f64| json!({"rfilename": n, "size": (gb * 1e9) as u64, "lfs": {"sha256": "a".repeat(64)}});
            let v = json!({"id": "new/name", "sha": "c".repeat(40), "gated": if owner == "closed" { json!("manual") } else { json!(false) },
                "siblings": [file("x-Q4_K_M.gguf", 6.0), file("x-Q8_0.gguf", 20.0), {"rfilename": "README.md", "size": 1}]});
            match repo.as_str() {
                "none" => StatusCode::UNAUTHORIZED.into_response(),
                "old" => axum::response::Redirect::temporary("/api/models/new/name").into_response(),
                "text" => Json(json!({"id": "a/text", "sha": "c", "siblings": []})).into_response(),
                _ => Json(v).into_response(),
            }
        }))
        .with_state(w.clone());
    tokio::spawn(async move { axum::serve(l, app).await.unwrap() });
    let dir = tempfile::tempdir().unwrap();
    let ends = Endpoints { authorize: format!("{base}/authorize"), token: format!("{base}/token") };
    (w, Arc::new(Fragua::with(dir.path(), ends, Some(base)).unwrap()), dir)
}

const CLIENT: &str = r#"{"installed":{"client_id":"1-x.apps.googleusercontent.com","client_secret":"s"}}"#;

/// Signs in as a browser would: first a stranger knocks, then the real answer comes.
async fn sign_in(f: &Arc<Fragua>, answer: &str) -> fragua_core::error::Result<()> {
    f.auth.import_client(CLIENT).unwrap();
    let login = f.auth.begin().await.unwrap();
    let url = url::Url::parse(&login.url).unwrap();
    let q: HashMap<_, _> = url.query_pairs().into_owned().collect();
    assert_eq!((q["scope"].as_str(), q["code_challenge_method"].as_str()), (fragua_core::auth::SCOPE, "S256"));
    let (back, state, answer) = (q["redirect_uri"].clone(), q["state"].clone(), answer.to_string());
    let browser = tokio::spawn(async move {
        let bad = reqwest::get(format!("{back}/?code=evil&state=guess")).await.unwrap();
        assert_eq!(bad.status(), 404);
        reqwest::get(format!("{back}/?{answer}&state={state}")).await.unwrap()
    });
    let r = f.auth.finish(login).await;
    browser.await.unwrap();
    r
}

fn hola() -> [Turn; 1] {
    [Turn::new("user", "hola")]
}

fn t4() -> Spec {
    Spec { variant: "VARIANT_GPU".into(), accelerator: "T4".into(), shape: "SHAPE_STANDARD".into() }
}

#[tokio::test]
async fn from_sign_in_to_answer_to_power_off() {
    let (w, f, _d) = world().await;
    sign_in(&f, "code=ok").await.unwrap();
    let never = CancellationToken::new();
    let m = f.power_on(&t4(), &Limits::default(), &never).await.unwrap();
    assert!(m.ours());
    assert_eq!(w.lock().unwrap().refreshes, 1, "one refresh is enough for every call");
    assert_eq!(w.lock().unwrap().executions, 1, "install and guard share one request");

    let turns = hola();
    let mut got = vec![];
    f.chat(&m.name, &turns, None, true, &never, |p| got.push(p)).await.unwrap();
    assert_eq!(w.lock().unwrap().thinks, Some(true));
    assert_eq!(got, [Piece::Thought { text: "mm".into() }, Piece::Text { text: "ñandú 🐦".into() },
        Piece::Done { tokens: 3, per_second: 9.5, full: false }]);

    f.power_off(&m.name).await.unwrap();
    assert!(w.lock().unwrap().on.is_empty());
}

#[tokio::test]
async fn stop_interrupts_the_machine() {
    let (w, f, _d) = world().await;
    sign_in(&f, "code=ok").await.unwrap();
    w.lock().unwrap().hang = true;
    let cancel = CancellationToken::new();
    let m = f.power_on(&t4(), &Limits::default(), &cancel).await.unwrap();
    for (deaf, code) in [(false, Code::Cancelled), (true, Code::NotStopped)] {
        w.lock().unwrap().deaf = deaf;
        w.lock().unwrap().told.clear();
        let c = CancellationToken::new();
        let e = f.chat(&m.name, &hola(), None, false, &c, |p| if matches!(p, Piece::Text { .. }) { c.cancel() }).await;
        assert_eq!(e.unwrap_err().code, code, "stopping counts only when the machine says so");
        assert_eq!(w.lock().unwrap().told, ["hush"]);
    }
    assert_eq!(w.lock().unwrap().interrupts, 2);
}

/// If the app dies, nobody says this and the machine cuts the answer.
#[tokio::test]
async fn stopping_during_the_handshake_does_not_dispatch_a_question() {
    let (w, f, _d) = world().await;
    sign_in(&f, "code=ok").await.unwrap();
    let stop = CancellationToken::new();
    w.lock().unwrap().cancel_handshake = Some(stop.clone());
    let turns = hola();
    let talk = f.chat("runtimes/fragua-1", &turns, None, false, &stop, |_| {});
    let e = tokio::time::timeout(Duration::from_secs(4), talk).await.expect("ignored Stop").unwrap_err();
    assert_eq!(e.code, Code::Cancelled);
    assert!(stop.is_cancelled());
    assert!(w.lock().unwrap().thinks.is_none());
    assert_eq!(w.lock().unwrap().interrupts, 0);
}

#[tokio::test]
async fn an_answer_in_course_says_that_someone_listens() {
    let (w, mut f, _d) = world().await;
    Arc::get_mut(&mut f).unwrap().ping = Duration::from_millis(200);
    sign_in(&f, "code=ok").await.unwrap();
    w.lock().unwrap().hang = true;
    let cancel = CancellationToken::new();
    let m = f.power_on(&t4(), &Limits::default(), &cancel).await.unwrap();
    let c = cancel.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(1500)).await;
        c.cancel()
    });
    assert_eq!(f.chat(&m.name, &hola(), None, false, &cancel, |_| {}).await.unwrap_err().code, Code::Cancelled);
    let told = w.lock().unwrap().told.clone();
    assert!(told.iter().filter(|t| **t == "here").count() >= 3, "{told:?}");
}

#[tokio::test]
async fn notices_a_machine_that_powered_itself_off() {
    let (w, mut f, _d) = world().await;
    Arc::get_mut(&mut f).unwrap().ping = Duration::from_millis(200);
    sign_in(&f, "code=ok").await.unwrap();
    w.lock().unwrap().hang = true;
    let never = CancellationToken::new();
    let m = f.power_on(&t4(), &Limits::default(), &never).await.unwrap();
    assert_eq!(f.status(&m.name).await.unwrap().stage, "ready");
    let start = Instant::now();
    // Both at once: the screen that watches the machine, and an answer half way.
    let die = async {
        tokio::time::sleep(Duration::from_millis(500)).await;
        w.lock().unwrap().dead = true;
        f.status(&m.name).await
    };
    let turns = hola();
    let (s, c) = tokio::join!(die, f.chat(&m.name, &turns, None, false, &never, |_| {}));
    assert_eq!(s.unwrap_err().code, Code::MachineGone);
    assert!(start.elapsed() < Duration::from_secs(8), "status took {:?}", start.elapsed());
    assert_eq!(c.unwrap_err().code, Code::MachineGone);
}

#[tokio::test]
async fn checks_again_when_shutdown_is_still_in_progress() {
    let (w, f, _d) = world().await;
    sign_in(&f, "code=ok").await.unwrap();
    let name = "runtimes/fragua-1";
    assert_eq!(f.status(name).await.unwrap().stage, "ready");
    w.lock().unwrap().stale_checks = 1;
    w.lock().unwrap().dead = true;
    let result = tokio::time::timeout(Duration::from_secs(11), f.status(name)).await;
    assert_eq!(result.expect("missed the second check").unwrap_err().code, Code::MachineGone);
    assert_eq!(w.lock().unwrap().stale_checks, 0);
}

/// On a real T4 one silence of 24 s ended `fragua cargar`, while the model went on loading and was ready later.
#[tokio::test]
async fn a_lost_answer_does_not_end_the_wait() {
    let (w, mut f, _d) = world().await;
    // Room for the three retries also on a busy computer.
    Arc::get_mut(&mut f).unwrap().retry = Duration::from_millis(200);
    sign_in(&f, "code=ok").await.unwrap();
    let name = "runtimes/fragua-1";
    let mut lost = vec![];
    w.lock().unwrap().drops = 3;
    assert_eq!(f.status_in_course(name, |e| lost.push(e.code)).await.unwrap().stage, "ready");
    assert_eq!(lost, [Code::Network; 3]);

    // It does not wait forever, nor for a machine that is no longer there.
    Arc::get_mut(&mut f).unwrap().retry = Duration::from_millis(20);
    w.lock().unwrap().drops = u32::MAX;
    assert_eq!(f.status_in_course(name, |_| {}).await.unwrap_err().code, Code::Network);
    w.lock().unwrap().dead = true;
    let mut asked = 0;
    assert_eq!(f.status_in_course(name, |_| asked += 1).await.unwrap_err().code, Code::MachineGone);
    assert_eq!(asked, 0);
}

#[tokio::test]
async fn the_first_failed_status_consumes_the_retry_budget() {
    let (w, mut f, _d) = world().await;
    Arc::get_mut(&mut f).unwrap().retry = Duration::from_millis(2);
    sign_in(&f, "code=ok").await.unwrap();
    w.lock().unwrap().session_delay = Duration::from_millis(100);
    w.lock().unwrap().drops = 1;
    let result = f.status_in_course("runtimes/fragua-1", |_| panic!("no time to retry")).await;
    assert_eq!(result.unwrap_err().code, Code::Network);
    assert_eq!(w.lock().unwrap().sessions, 1);
}

#[tokio::test]
async fn checks_for_other_machines_before_spending() {
    let (w, f, _d) = world().await;
    sign_in(&f, "code=ok").await.unwrap();
    let cancel = CancellationToken::new();
    w.lock().unwrap().broken_list = true;
    let r = f.power_on(&t4(), &Limits::default(), &cancel).await;
    assert_eq!(r.err().unwrap().code, Code::Network);
    w.lock().unwrap().broken_list = false;
    w.lock().unwrap().on = vec!["notebook-1".into(), "fragua-other".into()];
    let r = f.power_on(&t4(), &Limits::default(), &cancel).await;
    assert_eq!(r.err().unwrap().code, Code::TooManyMachines);
    assert_eq!(w.lock().unwrap().created, 0);
    assert_eq!(f.power_off("runtimes/notebook-1").await.unwrap_err().code, Code::BadInput);
    assert_eq!(w.lock().unwrap().on.len(), 2);
}

#[tokio::test]
async fn only_one_start_can_be_in_flight() {
    let (w, f, _d) = world().await;
    sign_in(&f, "code=ok").await.unwrap();
    let (gpu, limits, token) = (t4(), Limits::default(), CancellationToken::new());
    let (a, b) = tokio::join!(f.power_on(&gpu, &limits, &token), f.power_on(&gpu, &limits, &token));
    let (Ok(m), Err(e)) = (a, b) else { panic!("expected exactly one machine") };
    assert_eq!(e.code, Code::TooManyMachines);
    assert_eq!(w.lock().unwrap().created, 1);
    f.power_off(&m.name).await.unwrap();
}

#[tokio::test]
async fn a_proxy_rejection_alone_never_means_the_machine_is_off() {
    let (w, f, _d) = world().await;
    sign_in(&f, "code=ok").await.unwrap();
    let name = "runtimes/fragua-1";
    w.lock().unwrap().proxy_failures = 1;
    assert_eq!(f.status(name).await.unwrap().stage, "ready");
    assert_eq!(w.lock().unwrap().sessions, 2);
    w.lock().unwrap().proxy_failures = 2;
    assert_eq!(f.status(name).await.unwrap_err().code, Code::Network);
    w.lock().unwrap().proxy_failures = 1;
    w.lock().unwrap().dead = true;
    assert_eq!(f.status(name).await.unwrap_err().code, Code::MachineGone);
}

#[tokio::test]
async fn start_and_sign_out_are_serialized_across_clients() {
    let (w, f, d) = world().await;
    sign_in(&f, "code=ok").await.unwrap();
    let base = w.lock().unwrap().base.clone();
    let ends = Endpoints { authorize: format!("{base}/authorize"), token: format!("{base}/token") };
    let other = Fragua::with(d.path(), ends, Some(base)).unwrap();
    let (gpu, limits, token) = (t4(), Limits::default(), CancellationToken::new());
    let (a, b, logout) = tokio::join!(biased;
        f.power_on(&gpu, &limits, &token), other.power_on(&gpu, &limits, &token), other.sign_out()
    );
    let m = a.unwrap();
    assert_eq!(b.err().unwrap().code, Code::TooManyMachines);
    assert_eq!(logout.unwrap_err().code, Code::TooManyMachines);
    assert_eq!(other.sign_out().await.unwrap_err().code, Code::TooManyMachines);
    assert!(other.auth.signed_in());
    assert_eq!(w.lock().unwrap().created, 1);
    other.power_off(&m.name).await.unwrap();
    other.sign_out().await.unwrap();
    assert!(!f.auth.signed_in());
    assert_eq!(f.power_on(&gpu, &limits, &token).await.err().unwrap().code, Code::SignedOut);
}

#[tokio::test]
async fn acknowledged_delete_is_not_enough_while_the_machine_is_listed() {
    let (w, f, _d) = world().await;
    sign_in(&f, "code=ok").await.unwrap();
    let name = "runtimes/fragua-1";
    w.lock().unwrap().on.push("fragua-1".into());
    w.lock().unwrap().ignored_deletes = 3;
    assert_eq!(f.power_off(name).await.unwrap_err().code, Code::ShutdownFailed);
    assert_eq!(w.lock().unwrap().delete_calls, 3);
    assert_eq!(w.lock().unwrap().on.len(), 1);
    w.lock().unwrap().ignored_deletes = 1;
    f.power_off(name).await.unwrap();
    assert_eq!(w.lock().unwrap().delete_calls, 5);
    assert!(w.lock().unwrap().on.is_empty());
}

#[tokio::test]
async fn a_dead_guard_means_immediate_shutdown_without_repair() {
    let (w, f, _d) = world().await;
    sign_in(&f, "code=ok").await.unwrap();
    let m = f.power_on(&t4(), &Limits::default(), &CancellationToken::new()).await.unwrap();
    w.lock().unwrap().guard_failed = true;
    w.lock().unwrap().guard = None;
    assert_eq!(f.status(&m.name).await.unwrap_err().code, Code::MachineGone);
    assert!(w.lock().unwrap().guard.is_none());
    assert!(w.lock().unwrap().on.is_empty());
}

#[tokio::test]
async fn lost_or_expired_limits_never_get_a_new_budget() {
    let (w, f, d) = world().await;
    sign_in(&f, "code=ok").await.unwrap();
    let m = f.power_on(&t4(), &Limits::default(), &CancellationToken::new()).await.unwrap();
    let path = d.path().join("runtime.json");
    let mut lease = fragua_core::store::read::<Value>(&path).unwrap().unwrap();
    lease["started_at"] = json!(1);
    fragua_core::store::write(&path, &lease).unwrap();
    w.lock().unwrap().missing_timer = true;
    w.lock().unwrap().guard = None;
    assert_eq!(f.status(&m.name).await.unwrap_err().code, Code::Remote);
    assert!(w.lock().unwrap().on.is_empty());
    w.lock().unwrap().on.push("fragua-old".into());
    assert_eq!(f.status("runtimes/fragua-old").await.unwrap_err().code, Code::Remote);
    assert!(w.lock().unwrap().guard.is_none());
    assert!(w.lock().unwrap().on.is_empty());
}

#[tokio::test]
async fn never_leaves_a_machine_without_its_guard() {
    let (w, f, _d) = world().await;
    sign_in(&f, "code=ok").await.unwrap();
    w.lock().unwrap().no_guard = true;
    w.lock().unwrap().delete_failures = 1;
    let e = f.power_on(&t4(), &Limits::default(), &CancellationToken::new()).await.err().unwrap();
    assert_eq!(e.code, Code::Remote);
    assert!(w.lock().unwrap().on.is_empty(), "the machine was left on");
}

#[tokio::test]
async fn puts_the_guard_on_a_machine_left_without_it() {
    let (w, f, _d) = world().await;
    sign_in(&f, "code=ok").await.unwrap();
    let limits = Limits { idle_minutes: 8, max_minutes: 30 };
    let m = f.power_on(&t4(), &limits, &CancellationToken::new()).await.unwrap();
    let initial = w.lock().unwrap().guard.clone().unwrap();
    assert_eq!(initial["accelerator"], "T4");
    assert!(initial["started_at"].is_i64());
    assert!(initial.get("repair").is_none());
    w.lock().unwrap().bare = true;
    assert_eq!(f.status("runtimes/notebook-1").await.unwrap_err().code, Code::Remote);
    assert!(w.lock().unwrap().bare, "a machine of someone's notebook is not touched");
    assert_eq!(f.status(&m.name).await.unwrap().stage, "ready");
    assert!(!w.lock().unwrap().bare);
    let restored = w.lock().unwrap().guard.clone().unwrap();
    assert_eq!(restored["repair"], true);
    assert_eq!(restored["max_minutes"], 30);
    assert_eq!(restored["idle_minutes"], 8);
    assert_eq!(restored["started_at"], initial["started_at"]);

    w.lock().unwrap().missing_timer = true;
    assert_eq!(f.status("runtimes/notebook-1").await.unwrap().off_in_minutes, None);
    assert!(w.lock().unwrap().missing_timer);
    assert_eq!(f.status(&m.name).await.unwrap().off_in_minutes, Some(19.0));
    f.power_off(&m.name).await.unwrap();
}

#[tokio::test]
async fn powers_off_if_the_guard_cannot_be_restored() {
    let (w, f, _d) = world().await;
    sign_in(&f, "code=ok").await.unwrap();
    let m = f.power_on(&t4(), &Limits::default(), &CancellationToken::new()).await.unwrap();
    {
        let mut w = w.lock().unwrap();
        w.on.push("notebook-1".into());
        w.bare = true;
        w.no_guard = true;
    }
    assert_eq!(f.status("runtimes/notebook-1").await.unwrap_err().code, Code::Remote);
    assert_eq!(f.status(&m.name).await.unwrap_err().code, Code::Remote);
    assert_eq!(w.lock().unwrap().on, ["notebook-1"]);
    assert_eq!(w.lock().unwrap().guard.as_ref().unwrap()["repair"], true);
}

#[tokio::test]
async fn cancelling_the_start_leaves_nothing_on() {
    let (w, f, _d) = world().await;
    sign_in(&f, "code=ok").await.unwrap();
    let cancel = CancellationToken::new();
    let c = cancel.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(500)).await;
        c.cancel()
    });
    let e = f.power_on(&t4(), &Limits::default(), &cancel).await.err().unwrap();
    assert_eq!(e.code, Code::Cancelled);
    assert!(w.lock().unwrap().on.is_empty(), "the machine was left on");
}

#[tokio::test]
async fn says_why_there_is_no_machine() {
    let (w, f, _d) = world().await;
    sign_in(&f, "code=ok").await.unwrap();
    for (error, code) in [
        (json!({"code": 9, "message": "x"}), Code::NoCapacity),
        (json!({"code": 9, "details": [{"reason": "QUOTA_EXCEEDED_USAGE_TIME"}]}), Code::NoUnits),
        (json!({"code": 9, "details": [{"reason": "TOO_MANY_ACTIVE_RUNTIMES"}]}), Code::TooManyMachines),
    ] {
        w.lock().unwrap().create_error = Some(error);
        let e = f.power_on(&t4(), &Limits::default(), &CancellationToken::new()).await.err().unwrap();
        assert_eq!(e.code, code);
    }
}

#[tokio::test]
async fn sign_in_that_does_not_count() {
    let (w, f, _d) = world().await;
    assert_eq!(sign_in(&f, "error=access_denied").await.unwrap_err().code, Code::Cancelled);
    w.lock().unwrap().scope = Some("openid".into());
    assert_eq!(sign_in(&f, "code=ok").await.unwrap_err().code, Code::Forbidden);
    assert!(!f.auth.signed_in());

    w.lock().unwrap().scope = None;
    sign_in(&f, "code=ok").await.unwrap();
    w.lock().unwrap().refused = true; // the user took the permission back
    assert_eq!(f.auth.access_token().await.unwrap_err().code, Code::SignedOut);
    assert!(!f.auth.signed_in());
    let bare = "\u{feff}{\"client_id\":\"1-x.apps.googleusercontent.com\",\"client_secret\":\"s\"}";
    f.auth.import_client(bare).unwrap(); // as other tools keep it
    for bad in [r#"{"web":{"client_id":"1-x.apps.googleusercontent.com"}}"#, r#"{"client_id":"x"}"#, "{}", "hola"] {
        assert_eq!(f.auth.import_client(bad).unwrap_err().code, Code::BadClient, "{bad}");
    }
}

#[tokio::test]
async fn any_model_of_hugging_face() {
    let (w, mut f, _d) = world().await;
    Arc::get_mut(&mut f).unwrap().hub = fragua_core::hub::Hub::at(&w.lock().unwrap().base).unwrap();
    let found = f.hub.find(" qwen 9b ", 15).await.unwrap();
    assert_eq!((found.repos.len(), found.repos[0].id.as_str(), found.repos[0].downloads), (2, "a/qwen", 5));
    // A repository that changed its name, and one of its files.
    let files = f.hub.find("https://huggingface.co/a/old", 15).await.unwrap().files.unwrap();
    assert_eq!((files.repo.as_str(), files.models.len()), ("new/name", 2));
    assert_eq!(files.best.as_deref(), Some("new/name/x-Q4_K_M.gguf"), "the one that fits in a T4");
    assert_eq!(f.hub.find("a/old", 40).await.unwrap().files.unwrap().best, files.best);
    let one = f.hub.find("a/x:q8_0", 15).await.unwrap().files.unwrap();
    // 20 GB weights do not fit this T4. A 22 GiB card is an option only with a shorter window.
    assert_eq!((one.models.len(), one.models[0].memory, one.best), (1, 22, None));
    assert_eq!(one.models[0].context, 4096);
    assert!(one.models[0].memory_estimated && one.models[0].context_reduced);
    let roomy = f.hub.find("a/x:q8_0", 40).await.unwrap().files.unwrap();
    assert_eq!((roomy.models[0].memory, roomy.models[0].context), (40, 8192));
    assert!(!roomy.models[0].context_reduced);
    for (text, code) in [("a/none", Code::ModelNotFound), ("closed/x", Code::ModelGated), ("a/text", Code::NoModel), ("a/x:Q2", Code::NoModel)] {
        assert_eq!(f.hub.find(text, 15).await.unwrap_err().code, code, "{text}");
    }
    f.models.add(files.models[0].clone()).unwrap();
    assert_eq!(f.models.find("new/name/x-Q4_K_M.gguf").unwrap().unwrap().revision, "c".repeat(40));
}

#[tokio::test]
async fn carries_the_verified_driver_cache_to_another_machine() {
    let (w, f, d) = world().await;
    sign_in(&f, "code=ok").await.unwrap();
    let key = "a".repeat(64);
    let dir = format!("root/fragua/cuda/{key}");
    let sha = "2481a63c85a62cf889d2b149f1a52e985a9341750173fe01eff50cc27b5941b5";
    w.lock().unwrap().disk.insert(format!("{dir}/compiled.zip"), b"xxxx".to_vec());
    w.lock().unwrap().cuda = Some(json!({"key":key, "folder":format!("/{dir}"), "sha256":sha}));
    let s = f.status("runtimes/fragua-1").await.unwrap();
    f.wait_for_cache("runtimes/fragua-1", &s).await.unwrap();
    let path = d.path().join("cuda").join(&key);
    assert!(path.exists());
    w.lock().unwrap().disk.clear();
    let model = f.models.find("prueba").unwrap().unwrap();
    assert_eq!(f.load_tracked("runtimes/fragua-2", &model, false).await.unwrap().as_deref(), Some("load-1"));
    let manifest = format!("{dir}/incoming.json");
    for _ in 0..200 {
        if w.lock().unwrap().disk.contains_key(&manifest) { break; }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let w = w.lock().unwrap();
    assert_eq!(w.disk[&format!("{dir}/chunk0")], b"xxxx");
    assert_eq!(serde_json::from_slice::<Value>(&w.disk[&manifest]).unwrap(), json!({"chunks":1,"sha256":sha}));
}

#[tokio::test]
async fn the_first_message_uses_the_session_opened_during_load() {
    let (w, f, _d) = world().await;
    sign_in(&f, "code=ok").await.unwrap();
    let name = "runtimes/fragua-1";
    f.load(name, &f.models.find("prueba").unwrap().unwrap()).await.unwrap();
    for _ in 0..200 {
        if w.lock().unwrap().sessions == 2 { break; }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(w.lock().unwrap().sessions, 2);
    f.chat(name, &hola(), None, false, &CancellationToken::new(), |_| {}).await.unwrap();
    assert_eq!(w.lock().unwrap().sessions, 2);
}

#[tokio::test]
async fn sends_full_history_only_if_the_short_request_produced_no_output() {
    let (w, f, _d) = world().await;
    sign_in(&f, "code=ok").await.unwrap();
    let turns = [hola()[0].clone(), Turn::new("assistant", "one"), hola()[0].clone()];
    let memo = Recap { turns: 2, text: "old".into(), load_id: Some("old-worker".into()), think: Some(false) };
    let cancel = CancellationToken::new();
    f.chat("runtimes/fragua-1", &turns, Some(&memo), false, &cancel, |_| {}).await.unwrap();
    assert_eq!(w.lock().unwrap().chat_lengths, vec![1, 3]);
    w.lock().unwrap().halves = true;
    let e = f.chat("runtimes/fragua-1", &turns, Some(&memo), false, &cancel, |_| {}).await.unwrap_err();
    assert_eq!(e.code, Code::Remote);
    assert_eq!(w.lock().unwrap().chat_lengths, vec![1, 3, 1]);
}

#[tokio::test]
async fn a_photo_travels_once_and_only_to_a_model_that_sees() {
    let (w, f, home) = world().await;
    sign_in(&f, "code=ok").await.unwrap();
    let body = b"\xff\xd8\xffphoto";
    let mut ask = Turn::new("user", "what is it?");
    f.chats.attach(&mut ask, "cat.jpg", body).unwrap();
    f.chats.attach(&mut ask, "notes.txt", b"one").unwrap();
    let path = format!("root/fragua/photo-{}", ask.photos[0].sha256);
    let (cancel, name) = (CancellationToken::new(), "runtimes/fragua-1");

    // Nothing leaves this computer if the model cannot see it.
    for old in [true, false] {
        (w.lock().unwrap().old, w.lock().unwrap().blind) = (old, true);
        let e = f.answer(name, None, vec![ask.clone()], false, &cancel, |_| {}).await.unwrap_err();
        assert_eq!(e.code, Code::NoEyes);
    }
    assert!(w.lock().unwrap().disk.is_empty() && w.lock().unwrap().chat_lengths.is_empty());
    assert!(f.chats.list().unwrap().is_empty());

    w.lock().unwrap().blind = false;
    let chat = f.answer(name, None, vec![ask.clone()], false, &cancel, |_| {}).await.unwrap().chat;
    assert_eq!(w.lock().unwrap().disk[&path], body);
    assert_eq!(w.lock().unwrap().asked, json!([{ "role": "user", "images": [ask.photos[0].sha256],
        "content": "<file name=\"notes.txt\">\none\n</file>\n\nwhat is it?" }]));
    assert_eq!((chat.title.as_str(), &chat.turns[0]), ("what is it?", &ask));

    // It is there already, so it does not travel again.
    w.lock().unwrap().disk.insert(path.clone(), b"same".to_vec());
    let mut turns = chat.turns;
    turns.push(Turn::new("user", "more"));
    f.answer(name, Some(&chat.id), turns.clone(), false, &cancel, |_| {}).await.unwrap();
    assert_eq!(w.lock().unwrap().disk[&path], b"same");

    // Lost from this computer and from the machine: only a question about it fails.
    let kept = home.path().join("photos").join(&ask.photos[0].sha256);
    w.lock().unwrap().disk.clear();
    std::fs::remove_file(kept).unwrap();
    f.answer(name, Some(&chat.id), turns.clone(), false, &cancel, |_| {}).await.unwrap();
    let e = f.answer(name, None, vec![ask], false, &cancel, |_| {}).await.unwrap_err();
    assert_eq!(e.code, Code::Storage);

    // Another model, that only reads, can go on with the conversation.
    w.lock().unwrap().blind = true;
    f.answer(name, Some(&chat.id), turns, false, &cancel, |_| {}).await.unwrap();
}

#[tokio::test]
async fn reuses_the_chat_session_between_turns() {
    let (w, f, _d) = world().await;
    sign_in(&f, "code=ok").await.unwrap();
    for _ in 0..3 {
        f.chat("runtimes/fragua-1", &hola(), None, false, &CancellationToken::new(), |_| {}).await.unwrap();
    }
    assert_eq!(w.lock().unwrap().sessions, 1);
}

#[tokio::test]
async fn a_plugin_gets_the_photo_and_gives_a_result() {
    let (w, f, _d) = world().await;
    sign_in(&f, "code=ok").await.unwrap();
    let photo = vec![7u8; 3_000_000];
    let mut options = serde_json::Map::new();
    options.insert("height_mm".into(), json!(120));
    let job = f.run_plugin_tracked("runtimes/fragua-1", "foto-a-stl", "Mi foto.PNG", &photo, &options).await.unwrap();
    let ran = w.lock().unwrap().ran.clone().unwrap();
    assert_eq!(ran["job"], job);
    assert_eq!((&ran["input"], &ran["options"]["height_mm"], &ran["options"]["flat"]), (&json!("input.png"), &json!(120), &json!(true)));
    assert!(ran["program"].as_str().unwrap().contains("def main():") && ran["plugin"]["id"] == "foto-a-stl");
    let path = format!("root/fragua/jobs/{}/in/input.png", ran["job"].as_str().unwrap());
    assert_eq!(w.lock().unwrap().disk[&path], photo);

    let made = |path: &str, sha: &str| fragua_core::plugins::Made { path: path.into(), bytes: 4, sha256: sha.into(), report: json!({}) };
    let sha = "2481a63c85a62cf889d2b149f1a52e985a9341750173fe01eff50cc27b5941b5"; // of "xxxx"
    w.lock().unwrap().disk.insert("root/x.stl".into(), b"xxxx".to_vec());
    assert_eq!(f.bring("runtimes/fragua-1", &made("/root/x.stl", sha)).await.unwrap(), b"xxxx");
    let mut short = made("/root/x.stl", sha);
    short.bytes = 2;
    assert_eq!(f.bring("runtimes/fragua-1", &short).await.unwrap_err().code, Code::TooBig);
    assert_eq!(f.bring("runtimes/fragua-1", &made("/root/x.stl", &"0".repeat(64))).await.unwrap_err().code, Code::Network);
    assert_eq!(f.bring("runtimes/fragua-1", &made("/root/../x?y", sha)).await.unwrap_err().code, Code::Remote);

    w.lock().unwrap().ran = None;
    for (name, body, code) in [("x.heic", 5, Code::WrongFile), ("x.png", 0, Code::TooBig), ("x.png", fragua_core::plugins::BIGGEST + 1, Code::TooBig)] {
        let e = f.run_plugin("runtimes/fragua-1", "foto-a-stl", name, &vec![1; body], &options).await.unwrap_err();
        assert_eq!(e.code, code);
    }
    assert!(w.lock().unwrap().ran.is_none());
}

/// Windows gives 1 MB of stack to the main thread, and a big future is copied there several times.
#[tokio::test]
async fn nothing_overflows_a_small_stack() {
    let (_w, f, _d) = world().await;
    let (never, spec, limits, turns) = (CancellationToken::new(), t4(), Limits::default(), hola());
    let sizes = [
        std::mem::size_of_val(&f.power_on(&spec, &limits, &never)),
        std::mem::size_of_val(&f.status("runtimes/x")),
        std::mem::size_of_val(&f.status_in_course("runtimes/x", |_| {})),
        std::mem::size_of_val(&f.answer("runtimes/x", None, turns.to_vec(), false, &never, |_| {})),
        std::mem::size_of_val(&f.run_plugin("runtimes/x", "p", "x.png", &[], &Default::default())),
        std::mem::size_of_val(&f.hub.find("x", 15)),
    ];
    assert!(sizes.iter().all(|s| *s < 8 * 1024), "{sizes:?}");
}

#[tokio::test]
async fn stopped_answers_only_enter_history_with_visible_text() {
    let (_w, f, _d) = world().await;
    let stop = || Err(Error::new(Code::Cancelled, "stopped"));
    let save = |answer: &str| f.chats.save_answer(None, hola().to_vec(), None, answer.into(), stop());
    for blank in ["", " \n"] {
        assert_eq!(save(blank).unwrap_err().code, Code::Cancelled);
    }
    assert!(f.chats.list().unwrap().is_empty());
    let Answered { chat: partial, problem: None } = save("Hola…").unwrap() else { panic!("stopping is not a problem") };
    assert_eq!(partial.turns[1], Turn::new("assistant", "Hola…"));
    let mut next = partial.turns.clone();
    next.extend(hola());
    let r = f.chats.save_answer(Some(&partial.id), next, None, String::new(), stop());
    assert_eq!(r.unwrap_err().code, Code::Cancelled);
    assert_eq!(f.chats.open(&partial.id).unwrap().turns, partial.turns);
}

/// The next question must go on in the same chat, and not start a copy of it.
#[tokio::test]
async fn half_an_answer_is_saved_once() {
    let (w, f, _d) = world().await;
    sign_in(&f, "code=ok").await.unwrap();
    let never = CancellationToken::new();
    w.lock().unwrap().halves = true;
    let half = f.answer("runtimes/fragua-1", None, hola().to_vec(), false, &never, |_| {}).await.unwrap();
    assert_eq!((half.chat.turns[1].content.as_str(), half.problem.unwrap().code), ("half", Code::Remote));
    w.lock().unwrap().halves = false;
    let next = [half.chat.turns, hola().to_vec()].concat();
    let whole = f.answer("runtimes/fragua-1", Some(&half.chat.id), next, false, &never, |_| {}).await.unwrap();
    assert!(whole.problem.is_none());
    assert_eq!((f.chats.list().unwrap().len(), f.chats.open(&half.chat.id).unwrap().turns.len()), (1, 4));
}

#[tokio::test]
async fn a_long_conversation_keeps_its_summary_and_all_its_turns() {
    let (w, f, _d) = world().await;
    sign_in(&f, "code=ok").await.unwrap();
    let never = CancellationToken::new();
    let ask = |id: Option<String>, turns: Vec<Turn>| {
        let (f, never) = (f.clone(), never.clone());
        async move { f.answer("runtimes/fragua-1", id.as_deref(), turns, false, &never, |_| {}).await.unwrap().chat }
    };
    let c = ask(None, hola().to_vec()).await;
    assert_eq!((c.recap, &w.lock().unwrap().recalled), (None, &Value::Null));
    w.lock().unwrap().long = true;
    let c = ask(Some(c.id), [c.turns, hola().to_vec()].concat()).await;
    let recap = Some(Recap { turns: 2, text: "S".into(), ..Default::default() });
    assert_eq!((f.chats.open(&c.id).unwrap().recap, c.turns.len()), (recap.clone(), 4), "nothing is lost on this device");
    w.lock().unwrap().long = false;
    let c = ask(Some(c.id), [c.turns, hola().to_vec()].concat()).await;
    assert_eq!(w.lock().unwrap().recalled, json!({"turns": 2, "text": "S"}));
    assert_eq!(c.recap, recap);

    // Other words at the beginning: that summary is not of this conversation.
    let mut other = c.turns.clone();
    other[0].content = "adiós".into();
    assert_eq!(f.chats.recap(Some(&c.id), &other), None);
    assert_eq!(f.chats.recap(Some(&c.id), &c.turns[..2]), None);
}

#[tokio::test]
async fn chats_stay_in_their_folder() {
    let (_w, f, _d) = world().await;
    let turns = vec![Turn::new("user", "primera línea\nsegunda")];
    let c = f.chats.save(None, turns, None).unwrap();
    assert_eq!(f.chats.list().unwrap()[0].title, "primera línea");
    assert_eq!(f.chats.open(&c.id).unwrap().turns.len(), 1);
    assert_eq!(f.chats.open("../session").unwrap_err().code, Code::BadInput);
    f.chats.delete(&c.id).unwrap();
    assert!(f.chats.list().unwrap().is_empty());
}
