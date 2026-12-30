import { Channel, invoke } from "@tauri-apps/api/core";

export type Rate = { low: number; high: number } | null;
export type Spec = { variant: string; accelerator: string; shape: string };
export type Offer = { spec: Spec; memory: number; rate: Rate };
export type Machine = { name: string; gpu: string; ours: boolean; memory: number; rate: Rate };
export type Model = {
  id: string; name: string; gigabytes: number; memory: number; es: string; en: string; license: string;
  eyes?: object; context?: number; memory_estimated?: boolean; context_reduced?: boolean;
};
export type Found = {
  repos: { id: string; downloads: number; likes: number }[];
  files: { repo: string; license: string; chat: boolean; models: Model[]; best: string | null } | null;
};
type Words = { name: string; about: string; steps: Record<string, string>; errors: Record<string, string>; notes: Record<string, string> };
export type Option = { id: string; default: number | boolean; min: number | null; max: number | null; es: string; en: string };
export type Options = Record<string, number | boolean>;
export type Plugin = { id: string; memory: number; accept: string[]; result: string; options: Option[]; es: Words; en: Words; license: string };
export type Report = { size_mm?: number[]; volume_cm3?: number; notes?: string[] };
export type Limits = { idle_minutes: number; max_minutes: number };
export type Status = {
  stage: "empty" | "installing" | "downloading" | "loading" | "warming" | "ready" | "working" | "done" | "failed";
  progress: number | null;
  model: string | null;
  guard_failed?: boolean;
  load_id?: string | null;
  sees?: boolean;
  job?: string | null;
  cuda_pending?: boolean;
  plugin: string | null;
  step: string | null;
  result: { sha256: string; report: Report } | null;
  detail: string | null;
  gpu_used_mb: number | null;
  gpu_total_mb: number | null;
  download_seconds?: number | null;
  load_seconds?: number | null;
  warm_seconds?: number | null;
  cuda_source?: "cold" | "machine" | "device" | null;
  drive?: "unavailable" | "reading" | "restored" | "saving" | "saved" | "failed" | null;
  on_minutes: number;
  off_in_minutes: number | null;
};
export type Turn = {
  role: string; content: string;
  files?: { name: string; text: string }[];
  /** The photo itself is kept on this device under its checksum. */
  photos?: { name: string; sha256: string }[];
};
/** What the model reads in the place of the first `turns`, once they no longer fit in its memory. */
export type Recap = { turns: number; text: string; load_id?: string; think?: boolean };
export type Chat = { id: string; title: string; turns: Turn[]; recap?: Recap; updated?: number; incomplete?: boolean };
/** `problem` is what cut the answer; the part that came is already in the chat. */
export type Answered = Chat & { problem: Problem | null };
export type Summary = { id: string; title: string; updated: number };
export type Piece =
  | { kind: "text" | "thought"; text: string }
  | { kind: "folding" }
  | ({ kind: "summary" } & Recap)
  | { kind: "done"; tokens: number; per_second: number; full: boolean };
/** `file` is the one that caused it, when there were several. */
export type Problem = { code: string; detail: string; file?: string };

export const problem = (e: unknown): Problem =>
  typeof e === "object" && e !== null && "code" in e ? (e as Problem) : { code: "network", detail: String(e) };

export const api = {
  clearCache: () => invoke<void>("clear_cache"),
  account: () => invoke<{ has_client: boolean; signed_in: boolean }>("account"),
  importClient: (json: string) => invoke<void>("import_client", { json }),
  signIn: () => invoke<void>("sign_in"),
  signOut: () => invoke<void>("sign_out"),
  offers: () => invoke<Offer[]>("offers"),
  machines: () => invoke<Machine[]>("machines"),
  powerOn: (spec: Spec, limits: Limits) => invoke<Machine>("power_on", { spec, limits }),
  powerOff: (machine: string) => invoke<void>("power_off", { machine }),
  status: (machine: string) => invoke<Status>("status", { machine }),
  catalog: () => invoke<Model[]>("catalog"),
  loadModel: (machine: string, model: string, drive: boolean) => invoke<string | null>("load_model", { machine, model, drive }),
  findModels: (text: string, memory: number) => invoke<Found>("find_models", { text, memory }),
  addModel: (model: Model) => invoke<void>("add_model", { model }),
  forgetModel: (id: string) => invoke<void>("forget_model", { id }),
  plugins: () => invoke<Plugin[]>("plugin_list"),
  runPlugin: async (machine: string, plugin: string, file: File, options: Options) => {
    // A header takes only plain letters: the rest goes escaped, as JSON allows.
    const about = JSON.stringify({ machine, plugin, file: file.name, options }).replace(
      /[^\x20-\x7e]/g, (c) => `\\u${c.charCodeAt(0).toString(16).padStart(4, "0")}`);
    return invoke<string>("run_plugin", new Uint8Array(await file.arrayBuffer()), { headers: { about } });
  },
  saveResult: (machine: string, name: string, sha256: string, job?: string | null) =>
    invoke<{ path: string }>("save_result", { machine, name, sha256, job }),
  readSaved: (path: string) => invoke<ArrayBuffer>("read_saved", { path }),
  showSaved: (path: string) => invoke<void>("show_saved", { path }),
  halt: (machine: string) => invoke<void>("halt", { machine }),
  stop: () => invoke<void>("stop"),
  quit: () => invoke<void>("quit"),
  chats: () => invoke<Summary[]>("chats"),
  openChat: (id: string) => invoke<Chat>("open_chat", { id }),
  deleteChat: (id: string) => invoke<void>("delete_chat", { id }),
  renameChat: (id: string, title: string) => invoke<Summary[]>("rename_chat", { id, title }),
  exportChat: (id: string) => invoke<{ path: string }>("export_chat", { id }),
  addPhoto: (body: Uint8Array) => invoke<string>("add_photo", body),
  photo: (name: string) => invoke<ArrayBuffer>("photo", { name }),
  openLink: (url: string) => invoke<void>("open_link", { url }),
  chat: (machine: string, id: string | null, turns: Turn[], think: boolean, got: (p: Piece) => void) => {
    const on = new Channel<Piece>();
    on.onmessage = got;
    return invoke<Answered>("chat", { machine, id, turns, think, on });
  },
};
