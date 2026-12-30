import { Fragment, memo, useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import { createRoot } from "react-dom/client";
import { getCurrentWindow } from "@tauri-apps/api/window";
import Markdown from "react-markdown";
import gfm from "remark-gfm";
import "@fontsource-variable/saira/wdth.css";
import "@fontsource-variable/chivo";
import "@fontsource-variable/chivo-mono";
import "./style.css";
import "./ui.css";
import { History } from "./history";
import { api, problem, type Machine, type Model, type Offer, type Plugin, type Problem, type Recap, type Status, type Summary, type Turn } from "./api";
import { Chips, MOST, readFile, Sent, type Attachment } from "./attach";
import { AddModel } from "./hub";
import { texts, type Key, type Lang } from "./i18n";
import { Tool, TOOL_MINUTES } from "./tool";

const CLOUD = "https://console.cloud.google.com";
const STEPS: [Key, string][] = [
  ["step1", `${CLOUD}/apis/library/colaboratory.googleapis.com`],
  ["step2", `${CLOUD}/auth/overview`],
  ["step3", `${CLOUD}/auth/clients`],
];
const IDLE = 20;
const RETRY_WINDOW = 180_000;
/** Closes the window; if it does not obey, ends the program. */
const leave = () => void getCurrentWindow().destroy().catch(api.quit);
type T = (k: Key) => string;
type Live = { question: Turn; text: string; thought: string; folding: boolean; branch: boolean };

function App() {
  const [lang, setLang] = useState<Lang>(() => {
    const kept = localStorage.getItem("lang");
    return kept === "es" || kept === "en" ? kept : navigator.language.startsWith("en") ? "en" : "es";
  });
  const t: T = (k) => texts[lang][k];
  const num = (n: number, digits = 1) => n.toLocaleString(lang, { minimumFractionDigits: digits, maximumFractionDigits: digits });

  const [account, setAccount] = useState<{ has_client: boolean; signed_in: boolean } | null>(null);
  const [owned, setOwned] = useState<Machine[]>([]);
  const machine = owned[0] ?? null;
  const [others, setOthers] = useState<Machine[]>([]);
  const [status, setStatus] = useState<Status | null>(null);
  const [models, setModels] = useState<Model[]>([]);
  const [plugins, setPlugins] = useState<Plugin[]>([]);
  // The tool that was opened, and whether it is in view. Until the person chooses, one that has the machine is.
  const [toolId, setToolId] = useState<string | null>(null);
  const [toolOpen, setToolOpen] = useState<boolean | null>(null);
  const [chats, setChats] = useState<Summary[]>([]);
  const [chatId, setChatId] = useState<string | null>(null);
  const [turns, setTurns] = useState<Turn[]>([]);
  const [draft, setDraft] = useState(() => readDraft(null));
  // Keep unsent drafts separate from the saved conversations. Flush when switching or closing.
  const drafts = useRef(new Map<string | null, string>());
  useEffect(() => {
    const save = () => storeDraft(chatId, draft);
    const timer = window.setTimeout(save, 350);
    window.addEventListener("pagehide", save);
    return () => {
      window.clearTimeout(timer);
      window.removeEventListener("pagehide", save);
    };
  }, [chatId, draft]);
  const draftNow = useRef("");
  draftNow.current = draft;
  // What goes with the next message of each chat. Files are too big to keep like the text of a draft.
  const [attached, setAttached] = useState<Record<string, Attachment[]>>({});
  const loose = attached[chatId ?? ""] ?? [];
  const lastKey = useRef(0);
  const opening = useRef(0);
  const [live, setLive] = useState<Live | null>(null);
  const [recap, setRecap] = useState<Recap | null>(null);
  const [speed, setSpeed] = useState<number | null>(null);
  const [firstText, setFirstText] = useState<number | null>(null);
  const [timing, setTiming] = useState<{ machine: string; task: string; first: number; speed: number } | null>(null);
  const [full, setFull] = useState(false);
  const [incomplete, setIncomplete] = useState(false);
  const [busy, setBusy] = useState<"signing" | "starting" | "stopping" | null>(null);
  const [error, setError] = useState<Problem | null>(null);
  const [closing, setClosing] = useState(false);
  const [switching, setSwitching] = useState(false);
  const [checking, setChecking] = useState(false);
  const [confirmed, setConfirmed] = useState(false);
  const [connection, setConnection] = useState<"ok" | "retrying" | "lost">("ok");
  const [refresh, setRefresh] = useState(0);
  const lostSince = useRef<number | null>(null);
  const [job, setJob] = useState<string | null>(null);
  const dispatch = useRef(0);
  // Only a machine started for this job is ours to release if the job fails.
  const initialJob = useRef<string | null>(null);
  // Off unless asked: some models think for minutes about one sentence.
  const [think, setThink] = useState(() => localStorage.getItem("think") === "yes");
  // A saved chat is open and the person chose to power on to go on with it.
  const [resuming, setResuming] = useState(false);

  const forgetMachine = useCallback((name: string) => {
    setOwned((all) => all.filter((m) => m.name !== name));
    setStatus(null);
    setConnection("ok");
    setJob(null);
    setTiming(null);
    initialJob.current = null;
    lostSince.current = null;
  }, []);
  const fail = useCallback((e: unknown) => {
    const p = problem(e);
    if (p.code === "cancelled") return;
    setError(p);
    if (p.code === "signed_out") {
      setConfirmed(false);
      setAccount((a) => a && { ...a, signed_in: false });
    }
  }, []);

  const look = useCallback(async () => {
    setChecking(true);
    setConfirmed(false);
    try {
      const all = await api.machines();
      setOwned(all.filter((m) => m.ours));
      setStatus(null);
      setOthers(all.filter((m) => !m.ours));
      setConfirmed(true);
      setConnection("ok");
      lostSince.current = null;
    } finally {
      setChecking(false);
    }
  }, []);

  useEffect(() => {
    document.documentElement.lang = lang;
    localStorage.setItem("lang", lang);
  }, [lang]);
  useEffect(() => {
    api.account().then(setAccount, fail);
    api.catalog().then(setModels, fail);
    api.plugins().then(setPlugins, fail);
    api.chats().then(setChats, fail);
  }, [fail]);
  useEffect(() => {
    if (account?.signed_in) look().catch(fail);
  }, [account?.signed_in, look, fail]);

  // Set while the user powers off: what fails then, fails because of that.
  const leaving = useRef(false);
  const release = useCallback(async (m: Machine, reason: unknown) => {
    if (initialJob.current !== m.name || leaving.current) return fail(reason);
    initialJob.current = null;
    leaving.current = true;
    setBusy("stopping");
    try {
      await api.powerOff(m.name);
      forgetMachine(m.name);
      fail(reason);
    } catch {
      fail({ code: "shutdown_failed", detail: m.name });
    } finally {
      leaving.current = false;
      setBusy(null);
    }
  }, [fail, forgetMachine]);

  const showStatus = useCallback(async (m: Machine, s: Status) => {
    if (s.guard_failed) {
      setStatus(null);
      setConnection("lost");
      await release(m, { code: "timer", detail: "" });
      return;
    }
    // The CLI may have started another job while this window was disconnected.
    const active = s.job ?? s.load_id;
    if (job && active && job !== active) {
      initialJob.current = null;
      setJob(null);
      fail({ code: "changedJob", detail: "" });
    }
    if (initialJob.current === m.name) {
      if (s.stage === "failed") {
        // The screen of the tool goes away with the machine: its own words for the problem are said here.
        const words = plugins.find((p) => p.id === s.plugin)?.[lang].errors[s.detail ?? ""];
        await release(m, words ? { code: "tool", detail: words } : { code: "remote", detail: s.detail ?? "" });
        return;
      }
      if (s.stage === "ready" || s.stage === "done") initialJob.current = null;
    }
    setStatus(s);
  }, [release, plugins, lang, job, fail]);

  // Watches the machine: closely while a model loads or the end is near, calmly otherwise.
  const waiting = !!status && ["installing", "downloading", "loading", "warming", "working"].includes(status.stage);
  useEffect(() => {
    if (!machine || busy || !account?.signed_in || !confirmed) return;
    let over = false;
    let timer = 0;
    const tick = async () => {
      const requested = performance.now();
      let delay = 5000;
      try {
        const s = await api.status(machine.name);
        if (over) return;
        lostSince.current = null;
        setConnection("ok");
        delay = s.stage === "warming" ? 750 : waiting ? 2500 : (s.off_in_minutes ?? Infinity) < 0.5 ? 4000 : 15000;
        await showStatus(machine, s);
      } catch (e) {
        if (over || leaving.current) return;
        const code = problem(e).code;
        if (code === "machine_gone") {
          forgetMachine(machine.name);
          fail(e);
          return;
        }
        // Retry only observations. Dispatching a second job would discard the first.
        lostSince.current ??= requested;
        if (["network", "timeout"].includes(code) && performance.now() - lostSince.current + delay < RETRY_WINDOW) {
          setConnection("retrying");
        } else {
          setConnection("lost");
          await release(machine, e);
          return;
        }
      }
      if (!over) timer = window.setTimeout(tick, delay);
    };
    tick();
    return () => {
      over = true;
      clearTimeout(timer);
    };
  }, [machine, waiting, fail, busy, confirmed, account?.signed_in, release, showStatus, refresh, forgetMachine]);

  // Closing the window does not stop the spending: say it at that moment.
  const on = useRef(machine);
  on.current = machine;
  const starting = useRef(false);
  starting.current = busy === "starting";
  useEffect(() => {
    const off = getCurrentWindow().onCloseRequested((e) => {
      e.preventDefault();
      if (on.current) setClosing(true);
      else if (starting.current) {
        setClosing(true);
        void api.stop().catch(fail);
      }
      else leave();
    });
    return () => void off.then((f) => f());
  }, [fail]);

  useEffect(() => {
    if (closing && !busy && !machine) {
      setClosing(false);
      if (!error) leave();
    }
    if (!machine) setSwitching(false);
  }, [closing, busy, machine, error]);

  const signIn = async () => {
    setError(null);
    setBusy("signing");
    await api.signIn().then(async () => setAccount(await api.account())).catch(fail);
    setBusy(null);
  };
  const launch = async (offer: Offer | null, minutes: number, run: (m: Machine) => Promise<void | string | null>) => {
    if (busy || checking || !confirmed || connection !== "ok" || (!machine && !offer)) return;
    const current = ++dispatch.current;
    setError(null);
    setBusy("starting");
    setSwitching(false);
    let m = machine;
    try {
      if (!m && offer) {
        m = await api.powerOn(offer.spec, { idle_minutes: IDLE, max_minutes: minutes });
        initialJob.current = m.name;
        setOwned([m]);
      }
      if (!m) return;
      const started = await run(m);
      if (current !== dispatch.current) return;
      setTiming(null);
      setJob(typeof started === "string" ? started : null);
      // The regular watcher handles the first status too, including transient outages.
      setStatus(null);
      setRefresh((n) => n + 1);
    } catch (e) {
      if (current !== dispatch.current) return;
      if (m && problem(e).code === "machine_gone") {
        forgetMachine(m.name);
        fail(e);
      } else if (m) await release(m, e);
      else {
        fail(e);
        await look().catch(fail);
      }
    } finally {
      if (current === dispatch.current) setBusy(null);
    }
  };
  const halt = async () => {
    if (!machine) return;
    if (initialJob.current === machine.name) {
      await powerOff(machine);
      return;
    }
    setBusy("stopping");
    try {
      await api.halt(machine.name);
      setStatus(null);
      setJob(null);
    } catch (e) {
      fail(e);
    } finally {
      setBusy(null);
    }
  };
  const powerOff = async (m: Machine) => {
    if (m === machine) dispatch.current++;
    setBusy("stopping");
    leaving.current = true;
    try {
      if (m === machine) await api.stop().catch(() => {});
      await api.powerOff(m.name).catch((e) => { if (problem(e).code !== "machine_gone") throw e; });
      if (m === machine) forgetMachine(m.name);
      else setOwned((all) => all.filter((other) => other.name !== m.name));
      return true;
    } catch (e) {
      fail(problem(e).code === "signed_out" ? e : { code: "shutdown_failed", detail: m.name });
      return false;
    } finally {
      leaving.current = false;
      setBusy(null);
    }
  };

  const openChat = async (id: string | null) => {
    if (live) return;
    const request = ++opening.current;
    setToolOpen(false);
    setSwitching(false);
    setResuming(false);
    setSpeed(null);
    setFull(false);
    setError(null);
    try {
      const chat = id ? await api.openChat(id) : null;
      if (request !== opening.current) return;
      storeDraft(chatId, draftNow.current);
      if (draftNow.current) drafts.current.set(chatId, draftNow.current);
      else drafts.current.delete(chatId);
      setTurns(chat?.turns ?? []);
      setRecap(chat?.recap ?? null);
      setIncomplete(!!chat?.incomplete);
      setDraft(drafts.current.get(id) ?? readDraft(id));
      setChatId(id);
    } catch (e) {
      if (request === opening.current) fail(e);
    }
  };
  const attach = (files: File[]) => {
    const chat = chatId ?? "";
    const room = Math.max(0, MOST - loose.length);
    setError(files.length > room ? { code: "tooMany", detail: "" } : null);
    for (const file of files.slice(0, room)) {
      const key = ++lastKey.current;
      // The chat can get its name while the file is being read: look for it in all of them.
      const change = (now: (a: Attachment) => Attachment[]) => setAttached((all) => Object.fromEntries(
        Object.entries(all).map(([id, list]) => [id, list.flatMap((a) => (a.key === key ? now(a) : [a]))])));
      setAttached((all) => ({ ...all, [chat]: [...(all[chat] ?? []), { key, name: file.name, busy: true }] }));
      readFile(file).then((got) => change((a) => [{ ...a, ...got, busy: false }]), (e) => {
        change(() => []);
        fail({ ...problem(e), file: file.name });
      });
    }
  };
  const send = async (text: string, action: "write" | "branch" | "continue" = "write") => {
    if (!machine || live || busy || !confirmed || connection !== "ok") return;
    const going = action === "write" ? loose : [];
    if (going.some((a) => a.busy)) return;
    opening.current++;
    const branch = action === "branch";
    const files = going.flatMap((a) => (a.text === undefined ? [] : [{ name: a.name, text: a.text }]));
    let question: Turn = branch ? turns.at(-2)! : { role: "user", content: text, ...(files.length && { files }) };
    let asked = [...(branch ? turns.slice(0, -2) : turns), question];
    const started = performance.now();
    setFirstText(null);
    let frame = 0;
    let received = false;
    let latency = 0;
    if (action === "write") {
      drafts.current.delete(chatId);
      storeDraft(chatId, "");
      setDraft("");
      setAttached((all) => ({ ...all, [chatId ?? ""]: [] }));
    }
    setError(null);
    setSpeed(null);
    setFull(false);
    // Keep the question out of history until the model has actually answered.
    let now: Live = { question, text: "", thought: "", folding: false, branch };
    setLive(now);
    try {
      const photos: Turn["photos"] = [];
      for (const a of going) if (a.photo) photos.push({ name: a.name, sha256: await api.addPhoto(a.photo.body) });
      if (photos.length) {
        question = { ...question, photos };
        asked = [...asked.slice(0, -1), question];
        setLive(now = { ...now, question });
      }
      const chat = await api.chat(machine.name, branch ? null : chatId, asked, think, (p) => {
        if (p.kind === "done") {
          if (received && status?.model && on.current?.name === machine.name) {
            setTiming({ machine: machine.name, task: status.model, first: latency, speed: p.per_second });
          }
          setSpeed(p.per_second);
          setFull(p.full);
          return;
        }
        const first = !received && p.kind === "text" && !!p.text.trim();
        if (first) {
          received = true;
          latency = (performance.now() - started) / 1000;
          setFirstText(latency);
        }
        if (p.kind === "folding" || p.kind === "summary") now = { ...now, folding: p.kind === "folding" };
        else now = p.kind === "text" ? { ...now, text: now.text + p.text } : { ...now, thought: now.thought + p.text };
        // Show the first answer immediately. Batch bursts of tokens into one paint.
        if (first || p.kind !== "text" || !window.requestAnimationFrame) setLive(now);
        else if (!frame) frame = window.requestAnimationFrame(() => {
          frame = 0;
          setLive(now);
        });
      });
      setTurns(chat.turns);
      setRecap(chat.recap ?? null);
      setIncomplete(!!chat.incomplete);
      if (branch) {
        storeDraft(chatId, draftNow.current);
        if (draftNow.current) drafts.current.set(chatId, draftNow.current);
        else drafts.current.delete(chatId);
        setDraft("");
      }
      if (!branch && chatId == null) {
        storeDraft(null, "");
        setAttached(({ "": more = [], ...all }) => ({ ...all, [chat.id]: more }));
      }
      setChatId(chat.id);
      if (chat.problem && !leaving.current && on.current?.name === machine.name) fail(chat.problem);
      const { id, title, updated } = chat;
      if (updated != null && title != null) {
        setChats((old) => [{ id, title, updated }, ...old.filter((c) => c.id !== id)]);
      } else void api.chats().then(setChats, fail);
    } catch (e) {
      if (now.text.trim() && !branch) {
        setTurns([...asked, { role: "assistant", content: now.text }]);
      } else {
        setSpeed(null);
        if (action === "write") {
          setDraft((next) => next && text ? `${text}\n\n${next}` : text || next);
          setAttached((all) => ({ ...all, [chatId ?? ""]: [...going, ...(all[chatId ?? ""] ?? [])] }));
        }
      }
      // If that machine is already off, by the user or by itself, it was said elsewhere.
      if (!leaving.current && on.current?.name === machine.name) fail(e);
    }
    if (frame) window.cancelAnimationFrame(frame);
    setLive(null);
  };
  const remove = async (id: string) => {
    if (!window.confirm(t("confirmDelete"))) return;
    opening.current++;
    try {
      await api.deleteChat(id);
      if (id === chatId) await openChat(null);
      drafts.current.delete(id);
      storeDraft(id, "");
      setChats((all) => all.filter((chat) => chat.id !== id));
    } catch (e) {
      fail(e);
    }
  };

  const ready = status?.stage === "ready" && connection === "ok";
  useEffect(() => {
    if (ready) setResuming(false);
  }, [ready]);
  const reading = turns.length > 0 && !resuming && !switching;
  const using = plugins.find((p) => p.id === status?.plugin);
  const modelName = using ? (waiting ? using[lang].name : undefined) : models.find((m) => m.id === status?.model)?.name;
  // It stays there when it is not in view: it saves the result by itself when it is ready.
  const tool = plugins.find((p) => p.id === toolId) ?? using;
  // While it works the machine has no chat to offer, so there is nothing else to show.
  const showTool = !!tool && ((toolOpen ?? !!using) || (!!using && waiting && !reading));
  const spent = machine?.rate && status ? (machine.rate.high * status.on_minutes) / 60 : null;
  const offIn = connection === "ok" ? status?.off_in_minutes ?? null : null;
  const blocked = !confirmed || connection !== "ok";
  const heat = machine ? Math.min(1, Math.max(0.04, (offIn ?? IDLE) / IDLE)) : 0;

  return (
    <div className="app">
      <div className="bar" role="presentation" style={{ "--heat": heat } as React.CSSProperties} />
      <header>
        <strong className="mark">{t("appName")}</strong>
        {machine ? (
          <>
            <dl className="gauges">
              <div>
                <dt>{t("gpu")}</dt>
                <dd>{machine.gpu === "NONE" ? t("noGpu") : machine.gpu}</dd>
              </div>
              {modelName && (
                <div>
                  <dt>{t("model")}</dt>
                  <dd>{modelName}</dd>
                </div>
              )}
              {offIn !== null && (
                <div>
                  <dt>{t("offIn")}</dt>
                  <dd title={offIn < 2 ? t("offSoon") : undefined} role={offIn < 2 ? "alert" : undefined}
                    style={offIn < 2 ? {color: "var(--bad)"} : undefined}>{offIn < 1 ? "< 1" : Math.floor(offIn)} min</dd>
                </div>
              )}
              {(spent !== null || !machine.rate) && (
                <div>
                  <dt>{t("spent")}</dt>
                  <dd>{spent === null ? t("unknownCost") : `≈ ${num(spent, 2)} ${t("units")}`}</dd>
                </div>
              )}
            </dl>
            <button className="off" disabled={busy === "stopping" || checking} onClick={() => powerOff(machine)}>
              {busy === "stopping" ? t("poweringOff") : t("powerOff")}
            </button>
          </>
        ) : (
          <span className="state">{t(checking ? "checking" : busy === "starting" ? "starting" : !confirmed ? "unknown" : "off")}</span>
        )}
      </header>

      <nav aria-label="Chats">
        <button className="new" onClick={() => openChat(null)} disabled={!!live || !!busy}>
          {t("newChat")}
        </button>
        <History t={t} chats={chats} activeId={showTool ? null : chatId} disabled={!!live || !!busy} timing={timing}
          onOpen={openChat} onRemove={remove} onChange={setChats} onFail={fail} machine={machine} status={status} />
        {account?.signed_in && plugins.length > 0 && (
          <section className="tools" aria-label={t("tools")}>
            {plugins.map((p) => (
              <button key={p.id} className={showTool && p.id === tool.id ? "here" : ""} aria-current={showTool && p.id === tool.id} disabled={!!live || !!busy || checking || blocked || (waiting && !using)}
                onClick={() => (setToolId(p.id), setToolOpen(true), setError(null))}>
                {p[lang].name}
              </button>
            ))}
          </section>
        )}
        <footer>
          <button onClick={() => setLang(lang === "es" ? "en" : "es")}>{lang === "es" ? "English" : "Español"}</button>
          {account?.signed_in && !machine && (
            <button disabled={!!busy || checking || !confirmed} onClick={() => api.signOut().then(() => api.account()).then((a) => (setConfirmed(false), setAccount(a), setOthers([]), setToolOpen(false)), fail)}>{t("signOut")}</button>
          )}
        </footer>
      </nav>

      <main>
        {error && (
          <div className="error" role="alert">
            <p>{error.file && <b>{error.file}: </b>}{texts[lang][`e_${error.code}` as Key] ?? error.detail}</p>
            {["remote", "bad_input"].includes(error.code) && <code>{error.detail}</code>}
            <button aria-label="OK" onClick={() => setError(null)}>
              ×
            </button>
          </div>
        )}
        {account?.signed_in && blocked && !checking && (
          <div className="other reconnect" role="status">
            <p>{t(connection === "retrying" ? "retrying" : "verifyMachine")}</p>
            <button disabled={!!busy} onClick={() => {
              setError(null);
              if (!confirmed) void look().catch(fail);
              else {
                if (connection === "lost") lostSince.current = null;
                setRefresh((n) => n + 1);
              }
            }}>{t("retry")}</button>
            {machine && !status && connection === "retrying" && (job || initialJob.current === machine.name) && (
              <button disabled={!!busy} onClick={halt}>{t(initialJob.current === machine.name ? "cancelOff" : "cancel")}</button>
            )}
          </div>
        )}
        {owned.slice(1).map((m) => (
          <div className="other extra" key={m.name}>
            <p>{t("extraMachine")} <b>{m.gpu === "NONE" ? t("noGpu") : m.gpu}</b> · {m.name} · {m.rate
              ? `≈ ${num(m.rate.low)}–${num(m.rate.high)} ${t("units")} ${t("perHour")}` : t("unknownCost")}</p>
            <button disabled={!!busy || checking} onClick={() => powerOff(m)}>{t("powerOff")} {m.gpu}</button>
          </div>
        ))}
        {others.map((m) => (
          <div className="other" key={m.name}>
            <p>
              {t("other")} <b>{m.gpu === "NONE" ? t("noGpu") : m.gpu}</b>
            </p>
          </div>
        ))}

        {!account ? null : !account.signed_in && !reading ? (
          <Connect t={t} hasClient={account.has_client} waiting={busy === "signing"} onSignIn={signIn}
            onClient={(json) => api.importClient(json).then(() => api.account()).then((a) => (setAccount(a), setError(null)), fail)} />
        ) : showTool ? null : !switching && busy !== "starting" && (ready || live || (reading && (!waiting || using))) ? (
          <Talk key={chatId} t={t} num={num} turns={live?.branch ? turns.slice(0, -2) : turns} recap={recap} live={live} speed={speed} firstText={firstText} status={status} full={full} incomplete={incomplete} ready={(ready || !!live) && account.signed_in && !busy} onSend={send} onResume={() => setResuming(true)}
            resumeLabel={t(!account.signed_in ? "connect" : machine ? "loadModel" : "light")}
            onSwitch={() => (setSwitching(true), setError(null))}
            text={draft} setText={setDraft} attached={loose} onAttach={attach} context={models.find((m) => m.id === status?.model)?.context}
            onDetach={(key) => setAttached((all) => ({ ...all, [chatId ?? ""]: (all[chatId ?? ""] ?? []).filter((a) => a.key !== key) }))}
            think={think} onThink={(yes) => (setThink(yes), localStorage.setItem("think", yes ? "yes" : "no"))} />
        ) : busy === "starting" || waiting || checking || (machine && !status && connection !== "lost") ? (
          <section className="wait" aria-live="polite">
            <h1>{t(waiting ? (status!.stage as Key) : busy === "starting" ? "starting" : "checking")}</h1>
            {status?.stage === "downloading" && status.drive === "reading" && <p className="note">{t("drive_reading")}</p>}
            {(status?.stage === "loading" || status?.stage === "warming") && <p className="lead">{t("loadingLead")}</p>}
            <progress max={1} value={status?.progress ?? undefined} />
            {status?.progress != null && <span className="n">{Math.round(status.progress * 100)} %</span>}
            {!machine && busy === "starting" && <button onClick={() => api.stop().catch(fail)}>{t("cancel")}</button>}
            {machine && waiting && !busy && <button onClick={halt}>{t(initialJob.current === machine.name ? "cancelOff" : "cancel")}</button>}
          </section>
        ) : blocked ? null : (
          <Start t={t} num={num} lang={lang} models={models} machine={machine} status={status} onFail={fail}
            onStart={(o, id, minutes, drive) => launch(o, minutes, (m) => api.loadModel(m.name, id, drive))}
            onBack={switching ? () => setSwitching(false) : undefined}
            onList={() => api.catalog().then(setModels, fail)} />
        )}
        {account?.signed_in && tool && (
          <div className="keep" hidden={!showTool}>
            <Tool key={tool.id} t={t} num={num} lang={lang} plugin={tool} machine={machine} status={status} busy={busy === "starting" || (!!machine && !status && !blocked)} blocked={blocked || !!busy} job={job}
              cancelOff={!!machine && initialJob.current === machine.name}
              onSaved={(name, token) => {
                if (machine?.name === name && on.current?.name === name && job === token) void powerOff(machine);
              }}
              onRun={(offer, file, options) => launch(offer, TOOL_MINUTES, (m) => api.runPlugin(m.name, tool.id, file, options))}
              onHalt={() => (setToolId(tool.id), setToolOpen(true), halt())} onFail={fail} />
          </div>
        )}
      </main>

      {closing && machine && (
        <dialog open aria-labelledby="closing">
          <div>
            <h2 id="closing">{t(owned.length > 1 ? "closeMultiple" : "closeTitle")}</h2>
            <p>{t(owned.length > 1 ? "closeMultipleLead" : "closeLead")}</p>
            <button className="go" autoFocus disabled={busy === "stopping" || checking}
              onClick={async () => {
                const ok = await powerOff(machine);
                if (ok && owned.length === 1) leave();
                else if (!ok) setClosing(false);
              }}>
              {busy === "stopping" ? t("poweringOff") : owned.length > 1 ? `${t("powerOff")} ${machine.gpu} · ${machine.name}` : t("closeOff")}
            </button>
            <button onClick={leave} disabled={!!busy}>{t(owned.length > 1 ? "closeKeepAll" : "closeKeep")}</button>
            <button onClick={() => setClosing(false)}>{t("cancel")}</button>
          </div>
        </dialog>
      )}
    </div>
  );
}

function readDraft(id: string | null) {
  try { return localStorage.getItem("fragua.draft." + (id ?? "new")) ?? ""; } catch { return ""; }
}

function storeDraft(id: string | null, text: string) {
  const key = "fragua.draft." + (id ?? "new");
  try {
    if (text) localStorage.setItem(key, text);
    else localStorage.removeItem(key);
  } catch { /* The in-memory draft is still available. */ }
}

function Connect(p: { t: T; hasClient: boolean; waiting: boolean; onSignIn: () => void; onClient: (json: string) => void }) {
  const { t } = p;
  const file = useRef<HTMLInputElement>(null);
  return (
    <section className="start">
      <h1>{t(p.hasClient ? "connectTitle" : "clientTitle")}</h1>
      <p className="lead">{t(p.hasClient ? "connectLead" : "clientLead")}</p>
      {!p.hasClient && (
        <ol className="steps">
          {STEPS.map(([k, url]) => (
            <li key={k}>
              <span>{t(k)}</span>
              <button onClick={() => api.openLink(url)}>{t("open")}</button>
            </li>
          ))}
        </ol>
      )}
      {p.hasClient && (
        <div className="row">
          <button className="go" disabled={p.waiting} onClick={p.onSignIn}>
            {t(p.waiting ? "waiting" : "connect")}
          </button>
          {p.waiting && <button onClick={() => api.stop()}>{t("cancel")}</button>}
          {!p.waiting && <button onClick={() => file.current?.click()}>{t("changeClient")}</button>}
        </div>
      )}
      {!p.hasClient && (
        <div className="row">
          <button className="go" onClick={() => file.current?.click()}>
            {t("clientPick")}
          </button>
        </div>
      )}
      <input ref={file} type="file" accept=".json,application/json" hidden
        onChange={async (e) => {
          const f = e.target.files?.[0];
          e.target.value = "";
          if (f) p.onClient(await f.text());
        }} />
    </section>
  );
}

function Start(p: {
  t: T; num: (n: number, d?: number) => string; lang: Lang; models: Model[]; machine: Machine | null; status: Status | null;
  onStart: (o: Offer | null, model: string, minutes: number, drive: boolean) => void; onBack?: () => void; onList: () => Promise<void>; onFail: (e: unknown) => void;
}) {
  const { t, num, machine } = p;
  const [offers, setOffers] = useState<Offer[] | null>(null);
  const [gpu, setGpu] = useState("T4");
  const [model, setModel] = useState(() => p.status?.model ?? localStorage.getItem("model") ?? "");
  const [minutes, setMinutes] = useState(60);
  const [drive, setDrive] = useState(false);
  const { onFail } = p;
  const refresh = useCallback(() => {
    setOffers(null);
    api.offers().then(setOffers, (e) => { setOffers([]); onFail(e); });
  }, [onFail]);
  useEffect(() => { if (!machine) refresh(); }, [machine, refresh]);
  const offer = offers?.find((o) => o.spec.accelerator === gpu) ?? offers?.[0];
  const memory = machine?.memory ?? offer?.memory ?? 0;
  const fits = p.models.filter((m) => m.memory <= memory);
  // Profiles never change the selected GPU, its cost or a user's explicit choice.
  const own = (m: Model) => m.id.includes("/");
  const builtIn = fits.filter((m) => !own(m));
  const balanced = builtIn.find((m) => m.id === "qwen3.5-9b") ?? builtIn.at(-1);
  const chosen = fits.find((m) => m.id === model) ?? balanced ?? fits.at(-1);
  const choose = (id: string) => (setModel(id), localStorage.setItem("model", id));
  const profiles: [Key, Model | undefined][] = [
    ["quickProfile", builtIn[0]], ["balancedProfile", balanced], ["powerProfile", builtIn.at(-1)],
  ];
  // What a tool did, or failed to do, is told by the tool.
  const failed = p.status?.stage === "failed" && !p.status.plugin;

  return (
    <section className="start">
      <h1>{p.onBack ? t("switchModel") : failed ? t("failed") : machine ? t("empty") : t("title")}</h1>
      {failed ? <code className="why">{p.status!.detail}</code> : !machine && <p className="lead">{t("lead")}</p>}
      {!machine && (
        <fieldset className="gpus">
          <legend>{t("gpu")}</legend>
          {!offers ? <progress /> : !offers.length && <div className="row"><span>{t("noOffers")}</span><button onClick={refresh}>{t("retry")}</button></div>}
          {offers?.map((o) => (
            <label key={o.spec.accelerator}>
              <input type="radio" name="gpu" checked={o === offer} onChange={() => setGpu(o.spec.accelerator)} />
              <b>{o.spec.accelerator === "NONE" ? t("noGpu") : o.spec.accelerator}</b>
              <span>{o.memory ? `${o.memory} GB` : ""}</span>
              <span>{o.rate ? `≈ ${num(o.rate.low)}–${num(o.rate.high)} ${t("units")} ${t("perHour")}` : t("unknownCost")}</span>
            </label>
          ))}
        </fieldset>
      )}
      {builtIn.length >= 3 && (
        <div className="profiles" role="group" aria-label={t("profile")}>
          {profiles.map(([key, m]) => m && (
            <button key={key} type="button" aria-pressed={chosen?.id === m.id} onClick={() => choose(m.id)}>
              <strong>{t(key)}</strong>
              <span>{m.name}</span>
            </button>
          ))}
        </div>
      )}
      <fieldset className="models">
        <legend>{t("model")}</legend>
        {fits.map((m) => (
          <label key={m.id}>
            <input type="radio" name="model" checked={m.id === chosen?.id} onChange={() => choose(m.id)} />
            <b>{m.name}</b>
            <span>{m[p.lang]}{m.eyes && <em>{t("sees")}</em>}</span>
            <span className="n">{num(m.gigabytes)} GB</span>
            {own(m) && (
              <button type="button" className="x" aria-label={`${t("forget")}: ${m.name}`} title={t("forget")}
                onClick={() => api.forgetModel(m.id).then(p.onList).catch(onFail)}>
                ×
              </button>
            )}
          </label>
        ))}
      </fieldset>
      {chosen && (
        <p className="modelFacts">
          <b>{chosen.name}</b>
          {chosen.context != null && <span>{t(chosen.context_reduced ? "reducedContext" : "contextLength")} {num(chosen.context, 0)} {t("tokenCount")}</span>}
          {chosen.memory_estimated && <span>{t("estimatedMemory")} {num(chosen.memory, 0)} GB</span>}
          {chosen.license && <span>{t("licenseIs")} {chosen.license}</span>}
        </p>
      )}
      {(machine || offer) && <AddModel key={memory} t={t} num={num} lang={p.lang} memory={memory} onFail={onFail}
        onAdd={(m) => api.addModel(m).then(p.onList).then(() => choose(m.id)).catch(onFail)} />}
      <label className="note drive">
        <input type="checkbox" checked={drive} onChange={(e) => setDrive(e.target.checked)} />
        {t("driveOptIn")}
      </label>
      {machine ? (
        <div className="row">
          <button className="go" disabled={!chosen || (!drive && !!p.onBack && chosen.id === p.status?.model)} onClick={() => chosen && p.onStart(null, chosen.id, minutes, drive)}>
            {t("loadModel")}
          </button>
          {p.onBack && <button onClick={p.onBack}>{t("cancel")}</button>}
        </div>
      ) : (
        <div className="launch">
          <fieldset className="time">
            <legend>{t("limit")}</legend>
            {[30, 60, 120, 240].map((m) => (
              <label key={m}>
                <input type="radio" name="time" checked={m === minutes} onChange={() => setMinutes(m)} />
                <b>{m < 60 ? `${m} min` : `${m / 60} h`}</b>
              </label>
            ))}
          </fieldset>
          <p className="note">
            {offer && (offer.rate ? `${t("most")} ${num((offer.rate.high * minutes) / 60)} ${t("units")}. ` : `${t("unknownCost")}. `)}
            {t("idle")}
          </p>
          <button className="go" disabled={!offer || !chosen} onClick={() => offer && chosen && p.onStart(offer, chosen.id, minutes, drive)}>
            {t("light")} {offer && offer.spec.accelerator !== "NONE" ? offer.spec.accelerator : ""}
          </button>
        </div>
      )}
    </section>
  );
}

function Talk(p: {
  firstText: number | null; status: Status | null; incomplete: boolean;
  text: string; setText: (text: string) => void;
  attached: Attachment[]; onAttach: (files: File[]) => void; onDetach: (key: number) => void; context?: number;
  onSwitch: () => void; resumeLabel: string;
  t: T; num: (n: number, d?: number) => string; turns: Turn[]; recap: Recap | null; live: Live | null; speed: number | null; full: boolean; ready: boolean;
  onSend: (text: string, action?: "branch" | "continue") => void; onResume: () => void; think: boolean; onThink: (yes: boolean) => void;
}) {
  const { t, live, text, setText, status, attached } = p;
  const picker = useRef<HTMLInputElement>(null);
  const [over, setOver] = useState(false);
  const drop = useRef<(files: File[]) => void>(() => {});
  drop.current = (files) => p.ready && files.length && p.onAttach(files);
  useEffect(() => {
    const carries = (e: DragEvent) => e.dataTransfer?.types.includes("Files");
    const move = (e: DragEvent) => {
      if (!carries(e)) return;
      e.preventDefault();
      setOver(true);
    };
    const out = (e: DragEvent) => e.relatedTarget === null && setOver(false);
    const fall = (e: DragEvent) => {
      if (!carries(e)) return;
      e.preventDefault();
      setOver(false);
      drop.current([...e.dataTransfer!.files]);
    };
    window.addEventListener("dragover", move);
    window.addEventListener("dragleave", out);
    window.addEventListener("drop", fall);
    return () => {
      window.removeEventListener("dragover", move);
      window.removeEventListener("dragleave", out);
      window.removeEventListener("drop", fall);
    };
  }, []);
  const blind = attached.some((a) => a.photo) && status?.sees === false;
  // At four letters for each token it surely does not fit; the machine has the last word.
  const tooMuch = attached.reduce((n, a) => n + (a.text?.length ?? 0), 0) / 4 > (p.context ?? Infinity) * 0.875;
  const sendable = (!!text.trim() || attached.length > 0) && !attached.some((a) => a.busy) && !blind;
  const [halting, setHalting] = useState(false);
  useEffect(() => {
    if (!live) setHalting(false);
  }, [live]);
  const list = useRef<HTMLDivElement>(null);
  const follow = useRef(true);
  const [visible, setVisible] = useState(40);
  const offset = Math.max(0, p.turns.length - visible);
  const beforeExpand = useRef<number | null>(null);
  useLayoutEffect(() => {
    if (list.current && beforeExpand.current !== null) {
      list.current.scrollTop = list.current.scrollHeight - beforeExpand.current;
      beforeExpand.current = null;
    }
  }, [visible]);
  useEffect(() => {
    if (follow.current && list.current) list.current.scrollTop = list.current.scrollHeight;
  }, [p.turns, live]);
  const previous = p.turns.at(-2);
  const last = p.turns.at(-1);
  const [copy, setCopy] = useState<Key>("copy");
  useEffect(() => {
    if (copy === "copy") return;
    const timer = window.setTimeout(() => setCopy("copy"), 2500);
    return () => window.clearTimeout(timer);
  }, [copy]);
  const send = () => {
    if (!sendable || live || !p.ready) return;
    follow.current = true;
    p.onSend(text.trim());
  };
  return (
    <>
      <div className="talk" ref={list}
        onScroll={(e) => (follow.current = e.currentTarget.scrollHeight - e.currentTarget.scrollTop - e.currentTarget.clientHeight < 60)}>
        {p.turns.length === 0 && !live && <h1>{t("start")}</h1>}
        {p.ready && status?.drive && <p className="note">{t(`drive_${status.drive}`)}</p>}
        {p.ready && !live && !p.turns.length && status?.download_seconds != null && status.load_seconds != null && status.warm_seconds != null && (
          <p className="speed">
            {t("downloadTime")} {p.num(status.download_seconds)} s · {t("loadTime")} {p.num(status.load_seconds)} s · {t("warmTime")} {p.num(status.warm_seconds)} s
            {(status.cuda_source === "machine" || status.cuda_source === "device") && <> · {t("cachedGpu")}</>}
          </p>
        )}
        {offset > 0 && <button type="button" className="older" onClick={() => {
          if (list.current) beforeExpand.current = list.current.scrollHeight - list.current.scrollTop;
          follow.current = false;
          setVisible((v) => v + 40);
        }}>{t("showEarlier")} ({offset})</button>}
        {p.turns.slice(offset).map((m, i) => (
          <Fragment key={offset + i}>
            {offset + i === Math.max(p.recap?.turns ?? Infinity, offset) && p.recap && (
              <details className="thought recap">
                <summary>{t(p.recap.turns < offset ? "earlierSummary" : "recap")}</summary>
                <p>{p.recap.text}</p>
              </details>
            )}
            <Message turn={m} />
          </Fragment>
        ))}
        {live && (
          <>
            <Message turn={live.question} />
            {live.thought && (
              <details className="thought">
                <summary>{live.text ? t("thoughts") : t("thinking")}</summary>
                <p>{live.thought}</p>
              </details>
            )}
            {live.text ? <Message turn={{ role: "assistant", content: live.text }} /> : !live.thought && <p className="pulse">{t(live.folding ? "folding" : "thinking")}</p>}
          </>
        )}
        {p.speed !== null && !live && (
          <p className="speed">
            {p.firstText !== null && <>{t("firstText")} {p.num(p.firstText, 2)} s · </>}
            {p.num(p.speed)} {t("tokens")}
          </p>
        )}
        {p.full && !live && <p className="full">{t("full")}</p>}
        {p.incomplete && !p.full && !live && <p className="full">{t("interrupted")}</p>}
        {!live && last?.role === "assistant" && (
          <div className="answerActions">
            <button className="copy" onClick={async () => {
              try {
                await navigator.clipboard.writeText(last.content);
                setCopy("copied");
              } catch { setCopy("copyFailed"); }
            }}>{t(copy)}</button>
            {p.ready && previous?.role === "user" && <button className="branch" onClick={() => {
              follow.current = true;
              p.onSend(previous.content, "branch");
            }}>{t("anotherAnswer")}</button>}
            {p.ready && <button className="continue" onClick={() => {
              follow.current = true;
              p.onSend(t("continuePrompt"), "continue");
            }}>{t("continueAnswer")}</button>}
          </div>
        )}
      </div>
      {p.ready ? (
        <form className={over ? "write over" : "write"} onSubmit={(e) => (e.preventDefault(), send())}>
          <Chips t={t} all={attached} onRemove={p.onDetach} />
          {over ? <p className="note">{t("dropHere")}</p> : blind ? <p className="note" role="status">{t("blind")}</p>
            : tooMuch && <p className="note" role="status">{t("tooMuch")}</p>}
          <textarea rows={2} value={text} placeholder={t("ask")} aria-label={t("ask")} autoFocus onChange={(e) => setText(e.target.value)}
            onPaste={(e) => {
              // Word and Excel copy the text and a picture of it: there the text is what matters.
              const files = [...e.clipboardData.files];
              if (files.length && !e.clipboardData.types.includes("text/plain")) (e.preventDefault(), p.onAttach(files));
            }}
            onKeyDown={(e) => {
              if (e.key === "Enter" && !e.shiftKey && !e.nativeEvent.isComposing) (e.preventDefault(), send());
            }} />
          {live ? (
            <button type="button" className="go" disabled={halting} onClick={() => (setHalting(true), api.stop())}>
              {t(halting ? "stopping" : "stop")}
            </button>
          ) : (
            <button className="go" disabled={!sendable}>
              {t("send")}
            </button>
          )}
          <label className="think" title={t("thinkHint")}>
            <input type="checkbox" checked={p.think} disabled={!!live} onChange={(e) => p.onThink(e.target.checked)} />
            {t("think")}
          </label>
          <input ref={picker} type="file" multiple hidden onChange={(e) => {
            p.onAttach([...(e.target.files ?? [])]);
            e.target.value = "";
          }} />
          <button type="button" className="attach" title={t("attachHint")} onClick={() => picker.current?.click()}>{t("attach")}</button>
          <button type="button" className="switch" disabled={!!live} onClick={p.onSwitch}>{t("switchModel")}</button>
        </form>
      ) : (
        <div className="saved">
          <p className="note">{t("offChat")}</p>
          <button className="go" onClick={p.onResume}>
            {p.resumeLabel}
          </button>
        </div>
      )}
    </>
  );
}

const Message = memo(function Message({ turn }: { turn: Turn }) {
  if (turn.role === "user") return (
    <>
      <Sent turn={turn} />
      {turn.content && <article className="mine">{turn.content}</article>}
    </>
  );
  return (
    <article className="its">
      <Markdown remarkPlugins={[gfm]}
        components={{ a: ({ href, children }) => <a href={href} onClick={(e) => (e.preventDefault(), href && api.openLink(href))}>{children}</a> }}>
        {turn.content}
      </Markdown>
    </article>
  );
});

// Without this the window would open a file that is dropped where nothing takes it, and the app would be gone.
for (const name of ["dragover", "drop"] as const) {
  window.addEventListener(name, (e) => e.dataTransfer?.types.includes("Files") && e.preventDefault());
}

createRoot(document.getElementById("root")!).render(<App />);
