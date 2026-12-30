import { useState } from "react";
import { api, type Found, type Model } from "./api";
import type { Key, Lang } from "./i18n";

/** Looks for a model in Hugging Face and adds one of its versions to the list. */
export function AddModel(p: {
  t: (k: Key) => string; num: (n: number, d?: number) => string; lang: Lang; memory: number;
  onAdd: (m: Model) => void; onFail: (e: unknown) => void;
}) {
  const { t, num } = p;
  const [text, setText] = useState("");
  const [busy, setBusy] = useState(false);
  const [found, setFound] = useState<Found | null>(null);
  const find = async (what: string) => {
    if (!what.trim()) return;
    setText(what);
    setBusy(true);
    setFound(null);
    await api.findModels(what, p.memory).then(setFound, p.onFail);
    setBusy(false);
  };
  const files = found?.files;
  // What can be used comes first, and above all the one to choose.
  const rank = (m: Model) => (m.id === files?.best ? 0 : m.memory <= p.memory ? 1 : 2);
  const models = files ? [...files.models].sort((a, b) => rank(a) - rank(b)) : [];
  return (
    <details className="add">
      <summary>{t("addModel")}</summary>
      <form onSubmit={(e) => (e.preventDefault(), find(text))}>
        <input type="search" value={text} placeholder={t("addHint")} aria-label={t("addHint")} onChange={(e) => setText(e.target.value)} />
        <button disabled={busy || !text.trim()}>{t(busy ? "searching" : "search")}</button>
      </form>
      {found && !files && !found.repos.length && <p className="note">{t("nothing")}</p>}
      {files && (
        <p className="note">
          {t("licenseIs")} {files.license}. {!files.chat && t("noChat")}
        </p>
      )}
      <ul>
        {found?.repos.map((r) => (
          <li key={r.id}>
            <button type="button" onClick={() => find(r.id)}>
              <b>{r.id}</b>
              <span className="n">
                {r.downloads.toLocaleString(p.lang)} {t("downloads")}
              </span>
            </button>
          </li>
        ))}
        {models.map((m) => (
          <li key={m.id}>
            <button type="button" disabled={m.memory > p.memory} onClick={(e) => (p.onAdd(m), (e.currentTarget.closest("details")!.open = false))}>
              <b>{m.name}
                {m.eyes && <small className="modelEstimate">{t("sees")}</small>}
                {m.memory_estimated && <small className="modelEstimate">{t("estimatedMemory")} {num(m.memory, 0)} GB</small>}
                {m.context_reduced && <small className="modelEstimate">{t("reducedContext")} {m.context && num(m.context, 0)} {t("tokenCount")}</small>}
              </b>
              <span>{m.id === files?.best ? t("best") : m.memory > p.memory ? t("noFit") : ""}</span>
              <span className="n">{num(m.gigabytes)} GB</span>
            </button>
          </li>
        ))}
      </ul>
    </details>
  );
}
