import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { api, type Machine, type Status, type Summary } from "./api";
import type { Key } from "./i18n";

type Props = {
  t: (k: Key) => string;
  chats: Summary[];
  activeId: string | null;
  disabled: boolean;
  onOpen: (id: string) => void;
  onRemove: (id: string) => void;
  onChange: (chats: Summary[]) => void;
  onFail: (e: unknown) => void;
  machine: Machine | null;
  status: Status | null;
  timing: { machine: string; task: string; first: number; speed: number } | null;
};

type Sample = {
  id: string; at: number; gpu: string; task: string; minutes: number; cost: number | null;
  download?: number | null; load?: number | null; warm?: number | null; source?: string | null;
  first?: number; speed?: number;
};
const logKey = "fragua.usage.v1";

function readLog(): Sample[] {
  try {
    const data = JSON.parse(localStorage.getItem(logKey) ?? "[]");
    if (Array.isArray(data)) return data.filter(x => x && typeof x.id === "string" && Number.isFinite(x.at)
      && typeof x.gpu === "string" && typeof x.task === "string" && Number.isFinite(x.minutes)
      && [x.download, x.load, x.warm, x.cost, x.first, x.speed].every(n => n == null || Number.isFinite(n))).slice(0, 40);
  } catch { /* Optional storage can be disabled. */ }
  return [];
}

function Usage({ t, machine, status, timing, onFail }: Pick<Props, "t" | "machine" | "status" | "timing" | "onFail">) {
  const [log, setLog] = useState(readLog);
  const [cleared, setCleared] = useState(false);
  const dialog = useRef<HTMLDialogElement>(null);
  useEffect(() => { if (machine) setCleared(false); }, [machine]);
  useEffect(() => {
    if (!machine?.ours || !status || !Number.isFinite(status.on_minutes)) return;
    const minutes = Math.max(status.on_minutes, 0);
    const entry: Sample = {
      id: machine.name, at: Date.now(), gpu: machine.gpu, task: status.plugin ?? status.model ?? "",
      minutes, cost: machine.rate ? machine.rate.high * minutes / 60 : null,
      download: status.download_seconds, load: status.load_seconds, warm: status.warm_seconds, source: status.cuda_source,
      ...(timing?.machine === machine.name && timing.task === status.model ? { first: timing.first, speed: timing.speed } : {})
    };
    setLog(previous => {
      const last = previous[0];
      if (last?.id === entry.id && last.task === entry.task && Math.floor(last.minutes * 4) === Math.floor(minutes * 4)
        && entry.download === last.download && entry.load === last.load && entry.warm === last.warm && last.source === entry.source
        && entry.first === last.first && entry.speed === last.speed) return previous;
      return [entry, ...previous.filter(x => x.id !== entry.id)].slice(0, 40);
    });
  }, [machine, status, timing]);
  useEffect(() => {
    try { localStorage.setItem(logKey, JSON.stringify(log)); } catch { /* Keep the in-memory view. */ }
  }, [log]);
  const seconds = (n?: number | null) => n == null ? "–" : n.toFixed(1) + " s";
  return <>
    <button className="usage-link" onClick={() => dialog.current?.showModal()}>{t("usageLog")}</button>
    <dialog ref={dialog} className="usage-dialog" aria-label={t("usageLog")}>
      <div className="usage-head"><h2>{t("usageLog")}</h2><button onClick={() => dialog.current?.close()}>{t("dismissLog")}</button></div>
      <p>{t(log.length ? "usageHint" : "emptyLog")}</p>
      {log.map(item => <article key={item.id}>
        <strong>{item.gpu} · {item.task || "–"}</strong>
        <time>{new Date(item.at).toLocaleString()}</time>
        <div>{item.minutes.toFixed(1)} min · {item.cost == null ? t("unknownCost") : "≈ " + item.cost.toFixed(2) + " " + t("units")}</div>
        {item.load != null && <small>{t("usagePhases")} {seconds(item.download)} / {seconds(item.load)} / {seconds(item.warm)}</small>}
        {item.first != null && item.speed != null && <small>{t("firstText")} {item.first.toFixed(2)} s · {item.speed.toFixed(1)} {t("tokens")}</small>}
        {item.source && <small>{t("usageSource")} {t(item.source === "device" ? "sourceDevice" : item.source === "machine" ? "sourceMachine" : "sourceCold")}</small>}
      </article>)}
      <p>{t("privacyHint")}</p>
      <div className="usage-controls">
        <button disabled={!log.length} onClick={() => setLog([])}>{t("forgetLog")}</button>
        <button disabled={!!machine || cleared} onClick={() => api.clearCache().then(() => setCleared(true), onFail)}>
          {t(cleared ? "cacheCleared" : "clearCache")}
        </button>
      </div>
    </dialog>
  </>;
}

export function History(props: Props) {
  const { t, chats, activeId, disabled, onOpen, onRemove, onChange, onFail } = props;
  const [filter, setFilter] = useState("");
  const [edit, setEdit] = useState<Summary | null>(null);
  const [saved, setSaved] = useState("");
  const [pending, setPending] = useState(false);
  const [count, setCount] = useState(50);
  const visible = chats.filter(c => c.title.toLocaleLowerCase().includes(filter.trim().toLocaleLowerCase()));
  const active = chats.find(c => c.id === activeId);
  // Reset before paint, so an immediate rename cannot be cancelled by a late effect.
  useLayoutEffect(() => { setSaved(""); setEdit(null); }, [activeId]);
  return <>
    {chats.length > 0 && <input className="find-chat" type="search" value={filter} placeholder={t("findChat")}
      aria-label={t("findChat")} onChange={e => { setFilter(e.target.value); setCount(50); }} />}
    <ul>
      {visible.slice(0, count).map(c => <li key={c.id} className={c.id === activeId ? "here" : ""}>
        <button title={c.title} aria-current={c.id === activeId} disabled={disabled || pending} onClick={() => onOpen(c.id)}>{c.title}</button>
        <button className="x" disabled={disabled || pending} aria-label={t("remove") + " · " + c.title} title={t("remove")} onClick={() => onRemove(c.id)}>×</button>
      </li>)}
      {visible.length > count && <li><button onClick={() => setCount(n => n + 50)}>{t("showChats")}</button></li>}
    </ul>
    {active && <div className="chat-tools">
      {edit?.id === activeId ? <form onSubmit={e => {
        e.preventDefault();
        if (!edit.title.trim() || pending || disabled) return;
        setPending(true);
        api.renameChat(edit.id, edit.title).then(items => { onChange(items); setFilter(""); setEdit(null); }, onFail).finally(() => setPending(false));
      }}>
        <input className="find-chat" autoFocus required maxLength={80} aria-label={t("renameChat")} value={edit.title}
          onChange={e => setEdit({ ...edit, title: e.target.value })} onKeyDown={e => { if (e.key === "Escape") setEdit(null); }} />
        <button disabled={disabled || pending || !edit.title.trim()}>{t("saveName")}</button>
        <button type="button" onClick={() => setEdit(null)}>{t("cancel")}</button>
      </form> : <>
        <button disabled={disabled || pending} onClick={() => setEdit(active)}>{t("renameChat")}</button>
        <button disabled={disabled || pending} onClick={() => {
          setPending(true);
          api.exportChat(active.id).then(result => setSaved(result.path), onFail).finally(() => setPending(false));
        }}>{t("exportChat")}</button>
      </>}
      {saved && <small role="status">{t("savedIn")} {saved}</small>}
    </div>}
    <Usage {...props} />
  </>;
}
