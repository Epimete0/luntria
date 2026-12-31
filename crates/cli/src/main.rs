//! `fragua`: everything the app does, from a terminal.
//! With `--json` each answer is one JSON value per line, for scripts and AI agents.

use clap::{Parser, Subcommand};
use fragua_core::colab::Machine;
use fragua_core::engine::{Limits, Piece, Status, Turn};
use fragua_core::error::{Code, Error, Result};
use fragua_core::{models, plugins, spend, store, Fragua};
use serde_json::{json, Map, Value};
use std::io::Write;
use std::path::PathBuf;
use tokio_util::sync::CancellationToken;

#[derive(Parser)]
#[command(name = "fragua", version, about = "Tu máquina de Google Colab, con un chat encima.")]
struct Args {
    /// Responde en JSON, para programas y agentes de IA
    #[arg(long, global = true)]
    json: bool,
    #[command(subcommand)]
    what: What,
}

#[derive(Subcommand)]
enum What {
    /// Conecta tu cuenta de Google. La primera vez, indica el archivo del cliente OAuth
    Entrar { cliente: Option<PathBuf> },
    /// Olvida la sesión en este equipo
    Salir,
    /// Muestra si hay sesión, tu plan y las máquinas encendidas. No gasta
    Estado,
    /// Lista las gráficas que te tocan y su gasto aproximado. No gasta
    Graficas,
    /// Lista los modelos que puedes cargar. No gasta
    Modelos,
    /// Enciende una máquina. GASTA unidades hasta que se apague
    Encender {
        /// T4, L4, A100, G4 o NONE (sin gráfica)
        grafica: String,
        /// Se apaga tras estos minutos sin mensajes
        #[arg(long, default_value_t = 20)]
        inactividad: u32,
        /// Se apaga tras estos minutos, pase lo que pase
        #[arg(long, default_value_t = 120)]
        maximo: u32,
        /// Confirma que la persona aceptó el gasto
        #[arg(long)]
        acepto_gasto: bool,
    },
    /// Busca modelos GGUF en Hugging Face, o muestra los archivos de un repositorio. No gasta
    Buscar {
        /// Palabras, `dueño/repositorio` o un enlace
        #[arg(required = true)]
        texto: Vec<String>,
    },
    /// Descarga un modelo en la máquina encendida y espera a que esté listo
    Cargar {
        /// Uno de `fragua modelos`, o `dueño/repositorio` de Hugging Face. Con `:Q8_0` al final eliges la versión
        modelo: String,
        /// Usa Mi unidad/Fragua/modelos si Drive ya está montado en la máquina
        #[arg(long)]
        drive: bool,
        /// Tras «Listo», espera hasta 60 s para guardar la caché CUDA. La máquina sigue gastando
        #[arg(long)]
        esperar_cache: bool,
    },
    /// Quita de la lista un modelo que agregaste
    Olvidar { modelo: String },
    /// Lista los plugins y sus opciones. No gasta
    Plugins,
    /// Usa un plugin con un archivo, en la máquina encendida, y guarda el resultado
    Usar {
        plugin: String,
        archivo: PathBuf,
        /// Por ejemplo: --opcion height_mm=120. Se puede repetir
        #[arg(long = "opcion", value_name = "NOMBRE=VALOR")]
        opciones: Vec<String>,
        /// Carpeta donde queda el resultado
        #[arg(long, default_value = ".")]
        carpeta: PathBuf,
    },
    /// Manda un mensaje al modelo cargado. Ctrl+C lo detiene
    Chat {
        mensaje: String,
        /// Deja que el modelo razone antes de responder. Demora mucho más
        #[arg(long)]
        razonar: bool,
        /// Guarda esta conversación en el historial local
        #[arg(long, conflicts_with = "historial")]
        nuevo: bool,
        /// Continúa una conversación guardada en este equipo
        #[arg(long, value_name = "ID")]
        historial: Option<String>,
        /// Adjunta un archivo de texto o una foto JPG o PNG. Se puede repetir. Para un PDF, usa la app
        #[arg(long, value_name = "ARCHIVO")]
        archivo: Vec<PathBuf>,
    },
    /// Lista el historial local o muestra los mensajes de un chat. No gasta
    Chats { id: Option<String> },
    /// Apaga la máquina de Luntria. Borra todo lo que hay en ella
    Apagar,
}

fn machine_json(m: &Machine) -> Value {
    json!({ "name": m.name, "gpu": m.runtime_spec.accelerator, "from_fragua": m.ours() })
}

/// The one machine that Fragua started. It never touches the ones opened elsewhere.
async fn ours(f: &Fragua) -> Result<Machine> {
    let mut all: Vec<_> = f.colab.machines().await?.into_iter().filter(Machine::ours).collect();
    if all.len() > 1 {
        return Err(Error::new(Code::TooManyMachines, "hay varias máquinas de Luntria, revisa «fragua estado»"));
    }
    all.pop().ok_or_else(|| Error::new(Code::MachineGone, "no machine is on"))
}

fn on_ctrl_c() -> CancellationToken {
    let cancel = CancellationToken::new();
    let c = cancel.clone();
    tokio::spawn(async move {
        let _ = tokio::signal::ctrl_c().await;
        c.cancel()
    });
    cancel
}

/// Prints a line. Whoever reads may leave before the end, as `head` does: that is not a failure.
fn out(line: impl std::fmt::Display) {
    let _ = writeln!(std::io::stdout(), "{line}");
}

/// What to tell a person. Programs read `code`.
fn explain(e: &Error) -> String {
    let d = &e.detail;
    match e.code {
        Code::NoClient => "falta tu llave de Google. Usa: fragua entrar <archivo.json>".into(),
        Code::SignedOut => "la sesión terminó. Usa: fragua entrar".into(),
        Code::ApiDisabled => "activa la API de Colab en tu proyecto de Google Cloud y reintenta".into(),
        Code::Forbidden => format!("Google no dio el permiso de Colab. Entra otra vez y deja marcada la casilla ({d})"),
        Code::NoCapacity => "Colab no tiene esa gráfica libre ahora. Prueba otra o espera unos minutos".into(),
        Code::NoUnits => "se acabaron tus unidades de Colab".into(),
        Code::TooManyMachines => format!("ya tienes una máquina encendida. Apágala antes de encender otra ({d})"),
        Code::RateLimited => "demasiados pedidos seguidos. Espera un minuto".into(),
        Code::MachineGone => "no hay ninguna máquina encendida".into(),
        Code::ShutdownFailed => format!("no se confirmó el apagado. Puede seguir gastando. Revisa «fragua estado» y usa «fragua apagar» ({d})"),
        Code::Remote => format!("la máquina respondió con un error: {d}"),
        Code::NotStopped => {
            "no se pudo confirmar que el modelo se detuvo. Si sigue escribiendo, se corta solo en un minuto".into()
        }
        Code::BadClient => format!(
            "ese archivo no es una llave de Google. Descárgalo de un cliente de tipo «App de escritorio» ({d})"
        ),
        Code::BadInput => d.clone(),
        Code::TooLong => "ese mensaje no cabe en la memoria del modelo. Acórtalo o usa un modelo con más memoria".into(),
        Code::NoEyes => "el modelo cargado no ve fotos. Carga uno que diga «ve fotos» en «fragua modelos»".into(),
        Code::Cancelled => "cancelado".into(),
        Code::Timeout => format!("tardó demasiado. Revisa tu internet y reintenta ({d})"),
        Code::Network => format!("falló la conexión. Revisa tu internet ({d})"),
        Code::ModelNotFound => "ese repositorio no existe en Hugging Face, o es privado".into(),
        Code::ModelGated => format!("{d} pide aceptar condiciones en Hugging Face. Busca una copia libre del mismo modelo"),
        Code::NoModel => format!("ahí no hay un archivo GGUF que se pueda cargar ({d})"),
        Code::WrongFile => format!("ese tipo de archivo no sirve. Usa: {d}"),
        Code::TooBig => format!("el archivo está vacío o pesa más de {d}"),
        Code::Storage => format!("no se pudo leer o guardar en este equipo ({d})"),
    }
}

enum Expected<'a> {
    Model(&'a str, Option<&'a str>),
    Plugin(&'a str, &'a str),
}

impl Expected<'_> {
    fn matches(&self, s: &Status) -> bool {
        match *self {
            Self::Model(id, load) => s.plugin.is_none() && s.stage != "done"
                && s.model.as_deref().is_none_or(|name| name == id)
                && load.is_none_or(|token| s.load_id.as_deref() == Some(token)),
            Self::Plugin(id, job) => s.plugin.as_deref() == Some(id) && s.stage != "ready"
                && s.job.as_deref().is_none_or(|token| token == job)
                && s.result.as_ref().is_none_or(|r| r.path.split('/').any(|part| part == job)),
        }
    }
}

/// Tells how a model or a plugin goes, until it is ready.
async fn follow(f: &Fragua, m: &Machine, as_json: bool, expected: Expected<'_>) -> Result<Status> {
    let mut last = String::new();
    loop {
        let mut quiet = false;
        let lost = |e: &Error| {
            if !std::mem::replace(&mut quiet, true) {
                let words = "La máquina no responde, pero puede seguir trabajando por su cuenta. Vuelvo a preguntar…";
                out(if as_json { json!({ "retrying": e }).to_string() } else { words.into() });
            }
        };
        let s = f.status_in_course(&m.name, lost).await.map_err(|e| match e.code {
            Code::Network | Code::Timeout => {
                Error::new(e.code, format!("{}. La máquina puede seguir encendida y gastando: revisa «fragua estado»", e.detail))
            }
            _ => e,
        })?;
        if !expected.matches(&s) || s.stage.is_empty() {
            return Err(Error::new(Code::Remote, "la tarea ha cambiado. Revisa «fragua estado»"));
        }
        let words = s.plugin.as_deref().and_then(|id| plugins::find(id).ok()).map(|(p, _)| p.es);
        let doing = words.as_ref().and_then(|w| w.steps.get(s.step.as_deref()?));
        let stage = match s.stage.as_str() {
            "installing" => "Instalando lo necesario",
            "downloading" => "Descargando",
            "loading" => "Cargando en la gráfica (la primera carga y preparación pueden tardar varios minutos)",
            "warming" => "Preparando la gráfica (puede tardar varios minutos)",
            "working" => doing.map_or("Trabajando", |t| t.trim_end_matches('…')),
            "ready" | "done" => "Listo",
            "failed" => "No resultó",
            other => other,
        };
        let step = s.progress.map_or(stage.into(), |p| format!("{stage} {:.0} %", p * 100.0));
        if step != last {
            out(if as_json { json!(s).to_string() } else { step.clone() });
            last = step;
        }
        match s.stage.as_str() {
            "ready" | "done" => return Ok(s),
            "failed" | "empty" => {
                let why = s.detail.unwrap_or_default();
                let why = words.and_then(|w| w.errors.get(&why).cloned()).unwrap_or(why);
                return Err(Error::new(Code::Remote, why));
            }
            _ => {
                let delay = if s.stage == "warming" { 750 } else { 2000 };
                tokio::time::sleep(std::time::Duration::from_millis(delay)).await;
            }
        }
    }
}

async fn run(a: &Args) -> Result<()> {
    let f = Fragua::open(&store::default_home()?)?;
    let show = |v: Value, text: String| out(if a.json { v.to_string() } else { text });
    match &a.what {
        What::Entrar { cliente } => {
            if let Some(p) = cliente {
                f.auth.import_client(&std::fs::read_to_string(p)?)?;
            }
            let login = f.auth.begin().await?;
            show(json!({ "open": login.url }), format!("Abre esta página y acepta:\n{}", login.url));
            let _ = open::that_detached(&login.url);
            f.auth.finish(login).await?;
            let plan = f.colab.plan().await?;
            show(json!({ "signed_in": true, "plan": plan }), format!("Listo. Plan: {plan}"));
        }
        What::Salir => {
            f.sign_out().await?;
            show(json!({ "signed_in": false }), "Sesión olvidada en este equipo.".into());
        }
        What::Estado => {
            if !f.auth.signed_in() {
                show(json!({ "signed_in": false }), "Sin sesión. Usa: fragua entrar".into());
                return Ok(());
            }
            // A plan lookup is optional. It must not hide machines that are still spending.
            let (plan, all) = tokio::join!(f.colab.plan(), f.colab.machines());
            let all = all?;
            let plan = plan.unwrap_or_else(|_| "desconocido".into());
            let mut list = vec![];
            for m in &all {
                let mut v = machine_json(m);
                if m.ours() {
                    match f.status(&m.name).await {
                        Ok(s) => v["status"] = json!(s),
                        Err(e) => v["error"] = json!(e),
                    }
                }
                list.push(v);
            }
            let text = list.iter().map(|m| format!("\n- {m}")).collect::<String>();
            let text = if text.is_empty() { "\nNinguna máquina encendida.".into() } else { text };
            show(json!({ "signed_in": true, "plan": plan, "machines": list }), format!("Plan: {plan}{text}"));
        }
        What::Graficas => {
            for o in f.colab.offers().await?.iter().filter(|o| o.eligible) {
                let (k, r) = (&o.key, spend::rate(&o.key.accelerator));
                let cost = r.map_or("gasto desconocido".into(), |r| format!("≈ {} a {} unidades por hora", r.low, r.high));
                let more = if k.high_memory() { " (más RAM)" } else { "" };
                show(json!({ "gpu": k, "units_per_hour": r }), format!("{}{more}: {cost}", k.accelerator));
            }
        }
        What::Modelos => {
            for m in f.models.list()? {
                let sees = if m.eyes.is_some() { " Ve fotos." } else { "" };
                show(json!(m), format!("{} · {} · {} GB · {}{sees}", m.id, m.name, m.gigabytes, m.es));
            }
        }
        What::Buscar { texto } => {
            let found = f.hub.find(&texto.join(" "), models::gpu_memory("T4")).await?;
            for r in &found.repos {
                show(json!(r), format!("{} · {} descargas", r.id, r.downloads));
            }
            for m in found.files.iter().flat_map(|x| &x.models) {
                let gpu = if m.memory == 0 { "sin gráfica".into() } else { format!("gráfica estimada de {} GB", m.memory) };
                let window = if m.context_reduced { "contexto reducido" } else { "contexto" };
                let sees = if m.eyes.is_some() { " · ve fotos" } else { "" };
                show(json!(m), format!("{} · {} GB · {gpu} · {window} de {} tokens{sees} · {}", m.id, m.gigabytes, m.context, m.license));
            }
            if found.repos.is_empty() && found.files.is_none() && !a.json {
                out("Nada con esas palabras.");
            }
        }
        What::Olvidar { modelo } => {
            f.models.remove(modelo)?;
            show(json!({ "forgotten": modelo }), format!("Olvidado: {modelo}"));
        }
        What::Plugins => {
            for p in plugins::list() {
                let mut text = format!("{} · {} · pide {} GB de gráfica\n  {}", p.id, p.es.name, p.memory, p.es.about);
                for c in &p.options {
                    text += &format!("\n  --opcion {}={}  {}", c.id, c.default, c.es);
                }
                let mut v = json!(p);
                for hidden in ["files", "packages"] {
                    v.as_object_mut().map(|o| o.remove(hidden));
                }
                show(v, text);
            }
        }
        What::Usar { plugin, archivo, opciones, carpeta } => {
            let mut options = Map::new();
            for o in opciones {
                let (k, v) = o.split_once('=').ok_or_else(|| Error::new(Code::BadInput, format!("falta el valor de {o}")))?;
                options.insert(k.trim().into(), serde_json::from_str(v.trim()).unwrap_or(json!(v)));
            }
            fn say<E>(e: String) -> impl FnOnce(E) -> Error {
                |_| Error::new(Code::BadInput, e)
            }
            let (p, _) = plugins::find(plugin).map_err(say("ese plugin no existe. Usa: fragua plugins".into()))?;
            p.options(&options).map_err(say(format!("una de esas opciones no sirve para {plugin}. Usa: fragua plugins")))?;
            if std::fs::metadata(archivo)?.len() > plugins::BIGGEST as u64 {
                return Err(Error::new(Code::TooBig, format!("{} MB", plugins::BIGGEST / 1_000_000)));
            }
            let body = std::fs::read(archivo).map_err(say(format!("no se pudo leer {}", archivo.display())))?;
            let m = ours(&f).await?;
            if models::gpu_memory(&m.runtime_spec.accelerator) < p.memory {
                return Err(Error::new(Code::BadInput, format!("{plugin} pide una gráfica de {} GB o más", p.memory)));
            }
            let name = archivo.file_name().unwrap_or_default().to_string_lossy();
            let job = Box::pin(f.run_plugin_tracked(&m.name, plugin, &name, &body, &options)).await?;
            let s = Box::pin(follow(&f, &m, a.json, Expected::Plugin(plugin, &job))).await?;
            let made = s.result.ok_or_else(|| Error::new(Code::Remote, "no result"))?;
            let body = f.bring(&m.name, &made).await?;
            let stem = archivo.file_stem().unwrap_or_default().to_string_lossy();
            let end = p.result.rsplit('.').next().unwrap_or("bin");
            let path = plugins::save(carpeta, &format!("{stem}.{end}"), &body)?;
            let mut text = format!("Guardado: {}", path.display());
            for k in made.report["notes"].as_array().into_iter().flatten().filter_map(Value::as_str) {
                text += &format!("\n- {}", p.es.notes.get(k).map_or(k, |t| t));
            }
            show(json!({ "saved": path, "report": made.report }), text);
        }
        What::Encender { grafica, inactividad, maximo, acepto_gasto } => {
            let gpu = grafica.to_uppercase();
            let cost = spend::at_most(&gpu, *maximo)
                .map_or("una cantidad desconocida de".into(), |u| format!("hasta ≈ {u:.1}"));
            let limits = Limits { idle_minutes: *inactividad, max_minutes: *maximo };
            if !limits.fine() {
                let e = "la inactividad debe ser de 5 minutos o más, y el máximo, entre la inactividad y 720";
                return Err(Error::new(Code::BadInput, e));
            }
            if !acepto_gasto {
                let e = format!("puede gastar {cost} unidades en {maximo} minutos; repite con --acepto-gasto");
                return Err(Error::new(Code::BadInput, e));
            }
            let offers = f.colab.offers().await?;
            let spec = offers
                .iter()
                .filter(|o| o.eligible && o.key.accelerator == gpu)
                .min_by_key(|o| o.key.high_memory())
                .ok_or_else(|| Error::new(Code::BadInput, format!("tu cuenta no puede usar {gpu}")))?;
            // Ctrl+C while it starts must not leave a machine on.
            let m = f.power_on(&spec.key, &limits, &on_ctrl_c()).await?;
            show(machine_json(&m), format!("Encendida: {}. Se apaga sola; para apagarla ya: fragua apagar", m.name));
        }
        What::Cargar { modelo, drive, esperar_cache } => {
            let known = f.models.find(modelo)?;
            if known.is_none() && !modelo.contains('/') {
                return Err(Error::new(Code::BadInput, "ese modelo no está en la lista. Usa: fragua modelos"));
            }
            let m = ours(&f).await?;
            let model = match known {
                Some(m) => m,
                None => {
                    let memory = models::gpu_memory(&m.runtime_spec.accelerator);
                    let files = f.hub.find(modelo, memory).await?.files;
                    let files = files.ok_or_else(|| Error::new(Code::BadInput, "eso no es un repositorio de Hugging Face"))?;
                    let best = files.models.into_iter().find(|m| Some(&m.id) == files.best.as_ref());
                    let best = best.ok_or_else(|| Error::new(Code::BadInput, "ninguna de sus versiones cabe en esta gráfica"))?;
                    f.models.add(best.clone())?;
                    best
                }
            };
            if model.memory > models::gpu_memory(&m.runtime_spec.accelerator) {
                return Err(Error::new(Code::BadInput, format!("{} pide una gráfica de {} GB o más", model.name, model.memory)));
            }
            let load_id = Box::pin(f.load_tracked(&m.name, &model, *drive)).await?;
            let s = Box::pin(follow(&f, &m, a.json, Expected::Model(&model.id, load_id.as_deref()))).await?;
            if !a.json {
                if let (Some(d), Some(l), Some(w)) = (s.download_seconds, s.load_seconds, s.warm_seconds) {
                    let vision = s.vision_seconds.map(|v| format!(" (incluye {v:.1} s de prueba de visión)")).unwrap_or_default();
                    out(format!("Descarga e instalación {d:.1} s · Carga {l:.1} s{vision} · Preparación {w:.1} s"));
                }
                match s.drive.as_deref() {
                    Some("unavailable") => out("Drive no está montado en Colab."),
                    Some("saving") => out("Guardando en Drive en segundo plano."),
                    Some("saved" | "restored") => out("Copia disponible en Drive."),
                    Some("failed") => out("No se pudo usar la copia de Drive."),
                    _ => {}
                }
            }
            if *esperar_cache && (s.cuda_pending || s.cuda.is_some()) {
                show(json!({"waiting_for_cache":true}), "Esperando la caché de la gráfica…".into());
                Box::pin(f.wait_for_cache(&m.name, &s)).await?;
            }
        }
        What::Chats { id } => {
            if let Some(id) = id {
                let chat = f.chats.open(id)?;
                if a.json {
                    out(json!(chat));
                } else {
                    for t in chat.turns {
                        out(format!("{} · {}", t.role, t.content));
                    }
                }
            } else {
                for c in f.chats.list()? {
                    show(json!(c), format!("{} · {}", c.id, c.title));
                }
            }
        }
        What::Chat { mensaje, razonar, nuevo, historial, archivo } => {
            let mut turns = historial.as_ref().map(|id| f.chats.open(id).map(|c| c.turns)).transpose()?.unwrap_or_default();
            let mut question = Turn::new("user", mensaje.clone());
            for path in archivo {
                let name = path.file_name().unwrap_or_default().to_string_lossy();
                std::fs::read(path).map_err(Error::from).and_then(|body| f.chats.attach(&mut question, &name, &body))
                    .map_err(|e| Error::new(e.code, format!("{} ({name})", e.detail)))?;
            }
            turns.push(question);
            let m = ours(&f).await?;
            let stop = on_ctrl_c();
            let print = |p: Piece| match (&p, a.json) {
                (_, true) => out(json!(p)),
                (Piece::Text { text }, _) => {
                    let _ = write!(std::io::stdout(), "{text}");
                    let _ = std::io::stdout().flush();
                }
                (Piece::Done { tokens, per_second, full }, _) => {
                    let cut = if *full { ". Se cortó: se llenó la memoria del modelo" } else { "" };
                    out(format!("\n[{tokens} tokens, {per_second:.1} por segundo{cut}]"))
                }
                _ => {}
            };
            let r = if *nuevo || historial.is_some() {
                Box::pin(f.answer(&m.name, historial.as_deref(), turns, *razonar, &stop, print)).await.and_then(|answer| {
                    show(json!({"chat_id":answer.chat.id}), format!("Chat guardado · {}", answer.chat.id));
                    answer.problem.map_or(Ok(()), Err)
                })
            } else {
                Box::pin(f.chat(&m.name, &turns, None, *razonar, &stop, print)).await
            };
            if r.is_err() && !a.json {
                out(""); // the answer was cut in the middle of a line
            }
            r?;
        }
        What::Apagar => {
            let mine: Vec<_> = f.colab.machines().await?.into_iter().filter(Machine::ours).collect();
            let mut failures = vec![];
            for m in &mine {
                if let Err(e) = Box::pin(f.power_off(&m.name)).await {
                    failures.push(e.detail);
                }
            }
            if !failures.is_empty() {
                return Err(Error::new(Code::ShutdownFailed, failures.join(", ")));
            }
            show(json!({ "powered_off": mine.len() }), format!("Máquinas apagadas: {}", mine.len()));
        }
    }
    Ok(())
}

#[tokio::main]
async fn main() {
    let a = Args::parse();
    if let Err(e) = run(&a).await {
        if a.json {
            out(json!({ "error": e }));
        } else {
            eprintln!("Error: {}", explain(&e));
        }
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ready_must_belong_to_the_requested_load() {
        let expected = Expected::Model("m", Some("load-1"));
        let status = |id: &str, token: &str| Status {
            stage: "ready".into(), model: Some(id.into()), load_id: Some(token.into()), ..Default::default()
        };
        assert!(expected.matches(&status("m", "load-1")));
        assert!(!expected.matches(&status("m", "load-2")));
        assert!(!expected.matches(&status("other", "load-1")));
        assert!(!expected.matches(&Status { stage: "done".into(), ..Default::default() }));
    }

    #[test]
    fn never_save_a_result_from_a_different_job() {
        let expected = Expected::Plugin("tool", "job-1");
        let status = |job: &str, path: &str| Status {
            stage: "done".into(), plugin: Some("tool".into()), job: Some(job.into()),
            result: Some(plugins::Made { path: path.into(), bytes: 1, sha256: "0".repeat(64), report: json!({}) }),
            ..Default::default()
        };
        assert!(expected.matches(&status("job-1", "/root/fragua/jobs/job-1/out/file")));
        assert!(!expected.matches(&status("job-2", "/root/fragua/jobs/job-2/out/file")));
        assert!(!expected.matches(&status("job-1", "/root/fragua/jobs/job-2/out/file")));
    }

    #[test]
    fn local_chat_history_is_explicit() {
        let parse = |args: &[&str]| Args::try_parse_from(args).map(|a| a.what);
        assert!(matches!(parse(&["fragua", "chat", "hola"]), Ok(What::Chat { nuevo: false, historial: None, .. })));
        assert!(matches!(parse(&["fragua", "chat", "hola", "--nuevo"]), Ok(What::Chat { nuevo: true, .. })));
        assert!(matches!(parse(&["fragua", "chat", "--historial", "id", "hola"]), Ok(What::Chat { historial: Some(_), .. })));
        assert!(parse(&["fragua", "chat", "hola", "--nuevo", "--historial", "id"]).is_err());
    }
}
