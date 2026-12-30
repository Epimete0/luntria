import { useEffect, useRef, useState } from "react";
import { api, type Machine, type Offer, type Options, type Plugin, type Report, type Status } from "./api";
import type { Key, Lang } from "./i18n";
import { Viewer } from "./viewer";

/** The power-off of a machine that was started only for a tool. */
export const TOOL_MINUTES = 45;

type Saved = { sha256: string; name: string; path: string; stl: ArrayBuffer; report: Report };
type Recent = { path: string; size?: number[]; volume?: number; options?: Options };
const RECORDS = "fragua.recent-stl.v1";

function records(): Recent[] {
  try {
    const list = JSON.parse(localStorage.getItem(RECORDS) ?? "[]");
    if (!Array.isArray(list)) return [];
    return list.filter((r) => typeof r?.path === "string" && (!r.size || Array.isArray(r.size) && r.size.every(Number.isFinite))
      && (r.volume == null || Number.isFinite(r.volume))).slice(0, 12);
  } catch {
    return [];
  }
}
const DOING: Partial<Record<Status["stage"], Key>> = { installing: "toolInstalling", downloading: "toolDownloading", working: "working" };

/** Takes a photo, follows the work and shows the piece. */
export function Tool(p: {
  onSaved: (name: string, job: string) => void;
  t: (k: Key) => string; num: (n: number, d?: number) => string; lang: Lang; plugin: Plugin; machine: Machine | null;
  status: Status | null; busy: boolean; blocked: boolean; job: string | null; cancelOff: boolean; onRun: (offer: Offer | null, file: File, options: Options) => void; onHalt: () => void; onFail: (e: unknown) => void;
}) {
  const { t, num, plugin, machine, status, onFail } = p;
  const words = plugin[p.lang];
  const [file, setFile] = useState<File | null>(null);
  const [picture, setPicture] = useState("");
  const [options, setOptions] = useState<Options>(() => Object.fromEntries(plugin.options.map((o) => [o.id, o.default])));
  const [offer, setOffer] = useState<Offer | null>(null);
  const [loading, setLoading] = useState(true);
  const [retry, setRetry] = useState(0);
  const [decoding, setDecoding] = useState(false);
  const selection = useRef(0);
  const [saved, setSaved] = useState<Saved | null>(null);
  const [recent, setRecent] = useState(records);
  const [stuck, setStuck] = useState(false);
  const [autoOff, setAutoOff] = useState(false);
  const currentJob = useRef(p.job);
  currentJob.current = p.job;
  const input = useRef<HTMLInputElement>(null);

  useEffect(() => {
    let active = true;
    setOffer(null);
    setLoading(!machine);
    if (!machine) api.offers().then((all) => {
      if (active) setOffer(all.find((o) => o.memory >= plugin.memory) ?? null);
    }, (e) => { if (active) onFail(e); }).finally(() => { if (active) setLoading(false); });
    return () => { active = false; };
  }, [machine, plugin, onFail, retry]);

  const mine = status?.plugin === plugin.id ? status : null;
  const working = !!mine && ["installing", "downloading", "working"].includes(mine.stage);
  const made = mine?.stage === "done" ? mine.result : null;
  // The last one saved stays on the screen after a cancel or a power-off, until there is another.
  const shown = saved && (!made || made.sha256 === saved.sha256) ? saved : null;

  // The machine can power itself off at any moment, so the result comes home by itself as soon as it is ready.
  const matching = !!file && (!mine?.job || mine.job === p.job);
  const name = (matching ? file.name : plugin.result).replace(/\.[^.]*$/, "");
  const save = async () => {
    if (!machine || !made) return;
    setStuck(false);
    try {
      const { path } = await api.saveResult(machine.name, `${name}.${plugin.result.split(".").pop()}`, made.sha256, mine?.job);
      // Only keep the location, measurements and the options used by this window.
      const row: Recent = { path, size: made.report.size_mm, volume: made.report.volume_cm3, options: matching ? options : undefined };
      const list = [row, ...records().filter((r) => r.path !== path)].slice(0, 12);
      setRecent(list);
      try { localStorage.setItem(RECORDS, JSON.stringify(list)); } catch { /* The STL itself was saved. */ }
      setSaved({ sha256: made.sha256, name, path, stl: await api.readSaved(path), report: made.report });
      if (autoOff && matching && mine?.job && currentJob.current === mine.job) {
        setAutoOff(false);
        p.onSaved(machine.name, mine.job);
      }
    } catch (e) {
      setStuck(true);
      onFail(e);
    }
  };
  const asked = useRef("");
  useEffect(() => {
    if (!made || shown || asked.current === made.sha256) return;
    asked.current = made.sha256;
    save();
  });

  const pick = async (f: File | undefined) => {
    if (!f) return;
    const current = ++selection.current;
    setFile(null);
    setPicture("");
    setDecoding(false);
    if (!plugin.accept.includes(f.name.split(".").pop()!.toLowerCase()) || !f.name.includes(".")) {
      return onFail({ code: "wrong_file", detail: "" });
    }
    if (!f.size || f.size > 30_000_000) return onFail({ code: "too_big", detail: "" });
    // Reject corrupt input locally before any machine is started.
    setDecoding(true);
    try {
      const url = await new Promise<string>((resolve, reject) => {
        const reader = new FileReader();
        reader.onload = () => resolve(String(reader.result));
        reader.onerror = reader.onabort = () => reject(reader.error);
        reader.readAsDataURL(f);
      });
      if (window.createImageBitmap) {
        const bitmap = await window.createImageBitmap(f);
        bitmap.close();
      } else {
        const img = new window.Image();
        img.src = url;
        await img.decode();
      }
      if (current === selection.current) {
        setFile(f);
        setPicture(url);
      }
    } catch {
      if (current === selection.current) onFail({ code: "badPicture", detail: "" });
    } finally {
      if (current === selection.current) setDecoding(false);
    }
  };
  const run = (o: Options) => {
    if (p.blocked || decoding || !file || !machine && !offer) return;
    asked.current = "";
    setOptions(o);
    p.onRun(offer, file, o);
  };
  const next = plugin.options.find((o) => o.id === "attempt");
  const small = !!machine && machine.memory < plugin.memory;
  const problem = mine?.stage === "failed" ? words.errors[mine.detail ?? ""] : undefined;
  const history = recent.length > 0 && (
    <details className="pieces">
      <summary>{t("recentStl")} ({recent.length})</summary>
      <ul>
        {recent.map((r) => (
          <li key={r.path}>
            <code>{r.path}</code>
            <div>
              {r.size && <span>{r.size.map((n) => num(n)).join(" × ")} mm</span>}
              {r.volume != null && <span>{num(r.volume)} cm³</span>}
              {plugin.options.map((o) => {
                const value = r.options?.[o.id];
                if (typeof value !== "boolean" && typeof value !== "number") return null;
                return <span key={o.id}>{o[p.lang]} · {typeof value === "boolean" ? t(value ? "optionYes" : "optionNo") : value}</span>;
              })}
            </div>
          </li>
        ))}
      </ul>
      <button type="button" onClick={() => {
        if (!window.confirm(t("confirmClearStl"))) return;
        try {
          localStorage.removeItem(RECORDS);
          setRecent([]);
        } catch { onFail({ code: "storage", detail: "" }); }
      }}>{t("clearStl")}</button>
    </details>
  );

  if (p.busy || working)
    return (
      <section className="wait tool" aria-live="polite">
        {picture && <img src={picture} alt="" />}
        <h1>{(working && words.steps[mine.step ?? ""]) || t(working ? DOING[mine.stage]! : machine ? "toolInstalling" : "starting")}</h1>
        {mine?.stage !== "working" && <p className="lead">{t("firstTime")}</p>}
        <progress max={1} value={mine?.progress ?? undefined} />
        {mine?.progress != null && <span className="n">{Math.round(mine.progress * 100)} %</span>}
        {(!machine || working) && <button disabled={p.busy && !!machine} onClick={() => (working ? p.onHalt() : api.stop().catch(onFail))}>
          {t(p.cancelOff ? "cancelOff" : "halt")}
        </button>}
      </section>
    );

  if (made || (shown && !mine))
    return (
      <section className="start tool">
        <h1>{shown ? shown.name : t("saving")}</h1>
        {!shown && (stuck ? <button className="go" onClick={save}>{t("saveAgain")}</button> : <progress max={1} />)}
        {shown && (
          <>
            <Viewer stl={shown.stl} label={t("drawing")} t={t} />
            <dl className="facts">
              {shown.report.size_mm && (
                <div>
                  <dt>{t("size")}</dt>
                  <dd>{shown.report.size_mm.map((n) => num(n)).join(" × ")} mm</dd>
                </div>
              )}
              {shown.report.volume_cm3 != null && (
                <div>
                  <dt>{t("volume")}</dt>
                  <dd>{num(shown.report.volume_cm3)} cm³</dd>
                </div>
              )}
            </dl>
            <ul className="notes">
              <li>{t("closedMesh")}</li>
              {shown.report.notes?.map((k) => <li className="look" key={k}>{words.notes[k] ?? k}</li>)}
            </ul>
            <p className="note">
              {t("savedIn")} <code>{shown.path}</code>
            </p>
            <div className="row">
              <button className="go" onClick={() => api.showSaved(shown.path).catch(onFail)}>{t("showFile")}</button>
              {machine && matching && next && !p.blocked && (
                <button onClick={() => run({ ...options, [next.id]: ((options[next.id] as number) % (next.max ?? 99)) + 1 })}>{t("again")}</button>
              )}
              <button disabled={p.blocked} onClick={() => (setSaved(null), setFile(null), setPicture(""), made && p.onHalt())}>{t("another")}</button>
            </div>
          </>
        )}
        {history}
      </section>
    );

  return (
    <section className="start tool">
      <h1>{mine?.stage === "failed" ? t("toolFailed") : words.name}</h1>
      {mine?.stage === "failed" ? (
        problem ? <p className="lead">{problem}</p> : <code className="why">{mine.detail}</code>
      ) : (
        <p className="lead">{words.about}</p>
      )}
      <div className="photo">
        {decoding && <p className="note" role="status">{t("checkingPicture")}</p>}
        {picture && <img src={picture} alt={file?.name ?? ""} />}
        <button className={file ? "" : "go"} onClick={() => input.current?.click()}>{t(file ? "another" : "pick")}</button>
        <input ref={input} type="file" accept={plugin.accept.map((e) => `.${e}`).join(",")} hidden
          onChange={(e) => (pick(e.target.files?.[0]), (e.target.value = ""))} />
      </div>
      {file && (
        <form onSubmit={(e) => (e.preventDefault(), run(options))}>
          <div className="options">
            {plugin.options.map((o) => (
              <label key={o.id}>
                {typeof o.default === "boolean" ? (
                  <input type="checkbox" checked={options[o.id] as boolean} onChange={(e) => setOptions({ ...options, [o.id]: e.target.checked })} />
                ) : (
                  <input type="number" required min={o.min ?? undefined} max={o.max ?? undefined} value={Number.isNaN(options[o.id]) ? "" : (options[o.id] as number)}
                    onChange={(e) => setOptions({ ...options, [o.id]: e.target.valueAsNumber })} />
                )}
                {o[p.lang]}
              </label>
            ))}
          </div>
          <p className="note">
            {small ? t("toolSmall") : machine ? (status?.model && status.stage !== "failed" ? t("toolSwap") : t("firstTime"))
              : loading ? t("checkingOffers") : !offer ? t("noToolOffer")
              : (offer.rate ? t("toolCost").replace("{units}", num((offer.rate.high * TOOL_MINUTES) / 60)) : t("toolUnknown"))
                .replace("{gpu}", offer.spec.accelerator).replace("{max}", String(TOOL_MINUTES))}
          </p>
          <label className="note"><input type="checkbox" checked={autoOff} onChange={e => setAutoOff(e.target.checked)} /> {t("offAfterSave")}</label>
          <div className="row">
            <button className="go" disabled={p.blocked || small || (!machine && !offer)}>{t(!machine ? "makeOn" : mine ? "remake" : "make")}</button>
            {!machine && !loading && !offer && <button type="button" onClick={() => setRetry((n) => n + 1)}>{t("retry")}</button>}
          </div>
        </form>
      )}
      {history}
    </section>
  );
}
