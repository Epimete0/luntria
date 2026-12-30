import { useEffect, useState } from "react";
import worker from "pdfjs-dist/legacy/build/pdf.worker.min.mjs?url";
import { api, type Turn } from "./api";
import { type Key } from "./i18n";

/** Files in one message. */
export const MOST = 8;
/** In letters, as in `chats.rs`. */
const LONGEST = 400_000;
/** What the model gets of a photo: more pixels would only take longer to travel. */
const PIXELS = 1024 * 1024;

export type Attachment = {
  key: number;
  name: string;
  /** Still being read. */
  busy?: boolean;
  text?: string;
  pages?: number;
  photo?: { body: Uint8Array; url: string };
};
const wrong = (code: string) => ({ code, detail: "" });

export const dataUrl = (body: Blob) =>
  new Promise<string>((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => resolve(String(reader.result));
    reader.onerror = reader.onabort = () => reject(reader.error);
    reader.readAsDataURL(body);
  });

async function photo(file: File) {
  let bitmap: ImageBitmap;
  try {
    bitmap = await window.createImageBitmap(file);
  } catch {
    throw wrong("badPicture");
  }
  const { width, height } = bitmap;
  const scale = Math.min(1, Math.sqrt(PIXELS / (width * height)));
  const canvas = document.createElement("canvas");
  canvas.width = Math.max(1, Math.round(width * scale));
  canvas.height = Math.max(1, Math.round(height * scale));
  const brush = canvas.getContext("2d")!;
  brush.fillStyle = "#fff"; // JPEG has no transparency, and black would hide dark drawings
  brush.fillRect(0, 0, canvas.width, canvas.height);
  brush.drawImage(bitmap, 0, 0, canvas.width, canvas.height);
  bitmap.close();
  const small = await new Promise<Blob | null>((done) => canvas.toBlob(done, "image/jpeg", 0.9));
  if (!small) throw wrong("badPicture");
  return { photo: { body: new Uint8Array(await small.arrayBuffer()), url: await dataUrl(small) } };
}

async function pdf(body: ArrayBuffer) {
  const lib = await import("pdfjs-dist/legacy/build/pdf.mjs");
  lib.GlobalWorkerOptions.workerSrc = worker;
  const task = lib.getDocument({ data: body, verbosity: 0 });
  try {
    const all = await task.promise;
    let text = "";
    let letters = 0;
    for (let n = 1; n <= all.numPages; n++) {
      const page = await all.getPage(n);
      const { items } = await page.getTextContent();
      const words = items.map((i) => ("str" in i ? i.str + (i.hasEOL ? "\n" : "") : "")).join("").trim();
      letters += words.length;
      if (letters > LONGEST) throw wrong("long");
      if (words) text += `[p. ${n}]\n${words}\n\n`;
      page.cleanup();
    }
    if (!letters) throw wrong("noText");
    return { text: text.trim(), pages: all.numPages };
  } catch (e) {
    if (typeof e === "object" && e && "code" in e && typeof e.code === "string") throw e;
    throw wrong(e instanceof Error && e.name === "PasswordException" ? "locked" : "unreadable");
  } finally {
    void task.destroy();
  }
}

function plain(body: Uint8Array) {
  const [a, b] = body;
  let text: string;
  if ((a === 0xff && b === 0xfe) || (a === 0xfe && b === 0xff)) text = new TextDecoder(a === 0xff ? "utf-16le" : "utf-16be").decode(body);
  else {
    // No text has these, and every other kind of file has them soon.
    if (body.some((c) => c < 9 || (c > 13 && c < 27))) throw wrong("unreadable");
    try {
      text = new TextDecoder("utf-8", { fatal: true }).decode(body);
    } catch {
      text = new TextDecoder("windows-1252").decode(body); // what Excel writes in a CSV
    }
  }
  if (!text.trim()) throw wrong("unreadable");
  if (text.length > LONGEST) throw wrong("long");
  return { text };
}

export async function readFile(file: File): Promise<Pick<Attachment, "text" | "pages" | "photo">> {
  if (/^image\/(?!svg)/.test(file.type)) return photo(file);
  if (file.size > 60_000_000) throw wrong("long");
  const body = await file.arrayBuffer();
  const start = new TextDecoder("latin1").decode(body.slice(0, 1024));
  if (start.includes("%PDF-")) return pdf(body);
  if (body.byteLength > LONGEST * 4) throw wrong("long");
  return plain(new Uint8Array(body));
}

type T = (k: Key) => string;

/** What goes with the message that is being written. */
export function Chips(p: { t: T; all: Attachment[]; onRemove: (key: number) => void }) {
  if (!p.all.length) return null;
  return (
    <ul className="chips">
      {p.all.map((a) => (
        <li key={a.key} aria-busy={a.busy}>
          {a.photo && <img src={a.photo.url} alt="" />}
          <span>
            <b>{a.name}</b>
            <small>{a.busy ? p.t("reading") : a.pages ? `${a.pages} ${p.t(a.pages === 1 ? "page" : "pages")}` : p.t(a.photo ? "isPhoto" : "isText")}</small>
          </span>
          <button type="button" aria-label={`${p.t("detach")}: ${a.name}`} title={p.t("detach")} onClick={() => p.onRemove(a.key)}>×</button>
        </li>
      ))}
    </ul>
  );
}

const seen = new Map<string, Promise<string>>();

function Picture({ name, sha256 }: { name: string; sha256: string }) {
  const [url, setUrl] = useState("");
  const [big, setBig] = useState(false);
  useEffect(() => {
    let here = true;
    if (!seen.has(sha256)) seen.set(sha256, api.photo(sha256).then((body) => dataUrl(new Blob([body], { type: "image/jpeg" }))));
    seen.get(sha256)!.then((u) => here && setUrl(u), () => seen.delete(sha256));
    return () => void (here = false);
  }, [sha256]);
  if (!url) return <span className="attachedFile">{name}</span>;
  return (
    <button type="button" className={big ? "picture big" : "picture"} aria-expanded={big} title={name} onClick={() => setBig(!big)}>
      <img src={url} alt={name} />
    </button>
  );
}

function Text({ name, text }: { name: string; text: string }) {
  const [open, setOpen] = useState(false);
  return (
    <details className="attachedFile" onToggle={(e) => setOpen(e.currentTarget.open)}>
      <summary>{name}</summary>
      {open && <pre>{text}</pre>}
    </details>
  );
}

/** What went with a message that was already sent. */
export function Sent({ turn }: { turn: Turn }) {
  if (!turn.files?.length && !turn.photos?.length) return null;
  return (
    <div className="sent">
      {turn.photos?.map((photo) => <Picture key={photo.sha256} {...photo} />)}
      {turn.files?.map((file, i) => <Text key={i} {...file} />)}
    </div>
  );
}
