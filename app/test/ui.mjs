// Exercise the production bundle with an in-memory Tauri bridge. No account or network.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import { setTimeout as sleep } from "node:timers/promises";
import { mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import { JSDOM } from "jsdom";

const page = new URL("../dist/index.html", import.meta.url);
const script = readFileSync(page, "utf8").match(/<script\b[^>]*\bsrc="\/?([^"]+\.js)"/)?.[1];
assert.ok(script, "production bundle not found in dist/index.html");
const bundle = new URL(script, page);
const machine = { name: "runtimes/fragua-1", ours: true, memory: 15, gpu: "T4" };
const offer = { spec: { accelerator: "T4" }, memory: 15, rate: { low: 1.1, high: 1.2 } };
const catalog = ["small", "large"].map((id, i) => ({ id, name: id, gigabytes: 1 + i, memory: i * 15 }));
const find = (selector) => document.querySelector(selector);
async function until(ready) {
  for (let i = 0; i < 200; i++) {
    if (ready()) return;
    await sleep(15);
  }
  assert.fail("Unexpected screen: " + document.body.textContent);
}

async function open(t, handlers) {
  const { window } = new JSDOM('<div id="root"></div>', { url: "http://localhost/" });
  t.after(() => window.close());
  for (const name of ["window", "document", "localStorage", "HTMLElement", "MutationObserver", "Node", "Event"]) {
    globalThis[name] = window[name];
  }
  localStorage.setItem("lang", "es");
  window.createImageBitmap = async () => ({ close() {} });
  globalThis.FileReader = window.FileReader;
  mockWindows("main");
  const api = {
    account: () => ({ signed_in: true, has_client: true }),
    machines: () => [machine], offers: () => [offer], catalog: () => catalog,
    plugin_list: () => [], chats: () => [],
    status: () => ({ stage: "ready", model: "large", off_in_minutes: 10 }),
    ...handlers,
  };
  const calls = [];
  mockIPC((cmd, args) => {
    calls.push({ cmd, args });
    assert.ok(api[cmd], "Unexpected command " + cmd);
    return api[cmd](args);
  }, { shouldMockEvents: true });
  await import(bundle.href + "?" + encodeURIComponent(t.name));
  return (cmd) => calls.filter((c) => c.cmd === cmd).map((c) => c.args);
}

function edit(text) {
  const input = find("textarea");
  Object.getOwnPropertyDescriptor(window.HTMLTextAreaElement.prototype, "value").set.call(input, text);
  input.dispatchEvent(new Event("input", { bubbles: true }));
}

test("stopping before the first word restores the question and preserves a new draft", async (t) => {
  let stop;
  const calls = await open(t, {
    chat: ({ turns, on }) => {
      if (stop) return { id: "local", turns: [...turns, { role: "assistant", content: "ok" }] };
      on.onmessage({ kind: "thought", text: "..." });
      return new Promise((_, reject) => { stop = () => reject({ code: "cancelled" }); });
    },
    stop: () => stop(),
  });
  await until(() => find("textarea"));
  edit("one");
  await until(() => !find(".write .go").disabled);
  find(".write .go").click();
  await until(() => find(".thought"));
  edit("two");
  find(".write .go").click();
  await until(() => find("textarea").value === "one\n\ntwo");
  assert.equal(find(".mine"), null);
  edit("edited");
  await sleep(0);
  find(".write .go").click();
  await until(() => find(".its"));
  assert.deepEqual(calls("chat")[1].turns, [{ role: "user", content: "edited" }]);
});

for (const stage of ["loading", "warming"]) {
  test(stage + " shows the measured total in both languages", async (t) => {
    await open(t, { status: () => ({ stage, model: "large" }) });
    await until(() => find(".wait .lead"));
    assert.match(find(".wait .lead").textContent, /5 minutos/);
    find("footer button").click();
    await until(() => find(".wait .lead").textContent.includes("5 minutes"));
  });
}

for (const failure of ["dispatch", "worker", "shutdown"]) {
  test("a new machine is released after failure during " + failure, async (t) => {
    const calls = await open(t, {
      machines: () => [], power_on: () => machine,
      load_model: () => { if (failure === "dispatch") throw { code: "remote", detail: "dispatch" }; },
      status: () => ({ stage: "failed", detail: "worker" }),
      power_off: () => { if (failure === "shutdown") throw { code: "network" }; },
    });
    await until(() => find(".launch .go:enabled"));
    find(".launch .go").click();
    await until(() => find("[role=alert]"));
    assert.deepEqual(calls("power_off"), [{ machine: machine.name }]);
    if (failure === "shutdown") {
      assert.ok(find("header .off"));
      assert.match(find("[role=alert]").textContent, /confirmar el apagado/);
    } else assert.equal(find("header .off"), null);
  });
}

test("switching a model uses the current GPU and leaves other machines untouched", async (t) => {
  const calls = await open(t, {
    machines: () => [machine, { name: "runtimes/notebook", ours: false, gpu: "T4" }],
    load_model: () => { throw { code: "remote", detail: "test" }; },
  });
  await until(() => find(".write .switch"));
  assert.equal(find(".other button"), null);
  find(".write .switch").click();
  await until(() => find(".models input"));
  assert.equal(document.querySelectorAll(".models input").length, 2);
  find(".models input").click();
  await until(() => find(".start .go:enabled"));
  find(".start .go").click();
  await until(() => find("[role=alert]"));
  assert.deepEqual(calls("load_model"), [{ machine: machine.name, model: "small", drive: false }]);
  assert.equal(calls("power_off").length + calls("power_on").length, 0);
});

test("Drive is only requested when selected", async (t) => {
  const calls = await open(t, {
    load_model: () => null,
  });
  await until(() => find(".write .switch"));
  find(".write .switch").click();
  await until(() => find(".drive input"));
  assert.equal(find(".drive input").checked, false);
  find(".drive input").click();
  find(".models input").click();
  await until(() => find(".start .go:enabled"));
  find(".start .go").click();
  await until(() => calls("load_model").length);
  assert.equal(calls("load_model")[0].drive, true);
});

test("a saved chat can be read while signed out", async (t) => {
  const calls = await open(t, {
    account: () => ({ signed_in: false, has_client: true }),
    chats: () => [{ id: "test", title: "title" }],
    open_chat: () => ({ turns: [{ role: "user", content: "offline" }] }),
  });
  await until(() => find("nav li button"));
  find("nav li button").click();
  await until(() => find(".mine"));
  assert.equal(find(".mine").textContent, "offline");
  assert.equal(calls("machines").length + calls("offers").length, 0);
});

test("half an answer is kept, and the next question goes on in the same chat", async (t) => {
  const calls = await open(t, {
    chats: () => (calls && calls("chat").length ? [{ id: "kept", title: "one" }] : []),
    chat: ({ turns, on }) => {
      on.onmessage({ kind: "text", text: "half" });
      return { id: "kept", turns: [...turns, { role: "assistant", content: "half" }], problem: { code: "network", detail: "" } };
    },
  });
  await until(() => find("textarea"));
  for (const text of ["one", "two"]) {
    edit(text);
    await until(() => !find(".write .go").disabled);
    find(".write .go").click();
    await until(() => find("[role=alert]") && find("textarea").value === "" && document.querySelectorAll(".its").length === (text === "one" ? 1 : 2));
  }
  assert.deepEqual(calls("chat").map((c) => c.id), [null, "kept"]);
  assert.equal(document.querySelectorAll("nav li").length, 1);
});

test("a long chat says what the model remembers, and shows all of it", async (t) => {
  let end;
  const old = ["u1", "a1", "u2", "a2"].map((content, i) => ({ role: i % 2 ? "assistant" : "user", content }));
  await open(t, {
    chats: () => [{ id: "long", title: "long" }],
    open_chat: () => ({ id: "long", turns: old }),
    chat: ({ turns, on }) => new Promise((done) => {
      on.onmessage({ kind: "folding" });
      end = () => {
        const recap = { turns: 2, text: "the summary" };
        on.onmessage({ kind: "summary", ...recap });
        on.onmessage({ kind: "text", text: "a3" });
        on.onmessage({ kind: "done", tokens: 1, per_second: 5, full: true });
        done({ id: "long", recap, turns: [...turns, { role: "assistant", content: "a3" }] });
      };
    }),
  });
  await until(() => find("nav li button"));
  find("nav li button").click();
  await until(() => find(".mine") && find("textarea"));
  assert.equal(find(".recap"), null);
  edit("u3");
  await until(() => !find(".write .go").disabled);
  find(".write .go").click();
  await until(() => find(".pulse")?.textContent.includes("resumiendo"));
  end();
  await until(() => find(".recap"));
  const order = [...document.querySelectorAll(".talk > .mine, .talk > .its, .talk > .recap")].map((e) => e.className.match(/mine|its|recap/)[0]);
  assert.deepEqual(order, ["mine", "its", "recap", "mine", "its", "mine", "its"]);
  assert.match(find(".recap").textContent, /the summary/);
  assert.match(find(".full").textContent, /«sigue»/);
  assert.match(find(".speed").textContent, /Primer texto en .* s · 5,0 tokens por segundo/);
});

test("the empty chat reports the three measured load phases", async (t) => {
  await open(t, {
    status: () => ({ stage: "ready", model: "large", off_in_minutes: 10,
      download_seconds: 0, load_seconds: 1.5, warm_seconds: 2, cuda_source: "device" }),
  });
  await until(() => find(".speed"));
  assert.match(find(".speed").textContent, /Descarga e instalación 0,0 s · Carga 1,5 s · Preparación 2,0 s · Caché/);
});

test("a tool that fails on a new machine says why in words", async (t) => {
  const words = { name: "Tool", about: "", steps: {}, errors: { no_object: "No se ve un objeto." }, notes: {} };
  const calls = await open(t, {
    machines: () => [], power_on: () => machine, run_plugin: () => null, power_off: () => null,
    plugin_list: () => [{ id: "tool", memory: 15, accept: ["png"], result: "r.stl", options: [], es: words, en: words, license: "" }],
    status: () => ({ stage: "failed", plugin: "tool", detail: "no_object" }),
  });
  await until(() => find(".tools button:enabled"));
  find(".tools button").click();
  await until(() => find("input[type=file][accept='.png']"));
  const file = new window.File(["x"], "x.png");
  file.arrayBuffer = async () => new ArrayBuffer(1);
  globalThis.FileReader = window.FileReader;
  Object.defineProperty(find("input[type=file][accept='.png']"), "files", { value: [file] });
  find("input[type=file][accept='.png']").dispatchEvent(new Event("change", { bubbles: true }));
  await until(() => find(".tool form .go:enabled"));
  find(".tool form .go").click();
  await until(() => find("[role=alert]"));
  assert.match(find("[role=alert]").textContent, /No se ve un objeto\./);
  assert.doesNotMatch(find("[role=alert]").textContent, /no_object/);
  assert.equal(calls("power_off").length, 1);
});

test("a failed machine lookup does not report off or allow another start", async (t) => {
  let offline = true;
  const calls = await open(t, {
    machines: () => { if (offline) throw { code: "network" }; return []; },
  });
  await until(() => find(".reconnect button"));
  assert.match(find("header").textContent, /Estado sin confirmar/);
  assert.equal(find(".launch .go:enabled"), null);
  assert.equal(find("footer button:last-child").disabled, true);
  offline = false;
  find(".reconnect button").click();
  await until(() => find(".launch .go:enabled"));
  assert.equal(calls("machines").length, 2);
  assert.equal(calls("power_on").length, 0);
});

test("initial timeout allows recovery without dispatching or charging another job", async (t) => {
  let failures = 1;
  const calls = await open(t, {
    machines: () => [], power_on: () => machine, load_model: () => "first",
    status: () => {
      if (failures-- > 0) throw { code: "timeout" };
      return { stage: "ready", load_id: "first", model: "large" };
    },
  });
  await until(() => find(".launch .go:enabled"));
  find(".launch .go").click();
  await until(() => find(".reconnect button"));
  assert.equal(find("header .off").disabled, false);
  assert.ok(find(".reconnect button + button:enabled"));
  assert.match(find(".reconnect").textContent, /gastando/);
  find(".reconnect button").click();
  await until(() => find("textarea"));
  assert.equal(calls("power_on").length, 1);
  assert.equal(calls("load_model").length, 1);
  assert.equal(calls("power_off").length, 0);
});

test("the first timeout after switching allows cancellation without powering off", async (t) => {
  let dispatch = false;
  const calls = await open(t, {
    load_model: () => { dispatch = true; return "new-load"; },
    status: () => {
      if (dispatch) throw { code: "timeout" };
      return { stage: "ready", model: "large" };
    },
    halt: () => { dispatch = false; },
  });
  await until(() => find(".write .switch"));
  find(".write .switch").click();
  await until(() => find(".models input"));
  find(".models input").click();
  await until(() => find(".start .go:enabled"));
  find(".start .go").click();
  await until(() => find(".reconnect button + button:enabled"));
  find(".reconnect button + button").click();
  await until(() => find("textarea"));
  assert.deepEqual(calls("halt"), [{ machine: machine.name }]);
  assert.equal(calls("power_off").length, 0);
});

test("a prolonged outage after a new start still triggers shutdown", async (t) => {
  let current = 1;
  const calls = await open(t, {
    machines: () => [], power_on: () => machine, load_model: () => "first",
    status: () => { throw { code: "network" }; }, power_off: () => {},
  });
  await until(() => find(".launch .go:enabled"));
  t.mock.method(performance, "now", () => current);
  find(".launch .go").click();
  await until(() => find(".reconnect button"));
  current += 180001;
  find(".reconnect button").click();
  await until(() => calls("power_off").length);
  assert.deepEqual(calls("power_off"), [{ machine: machine.name }]);
});

test("a secondary Fragua machine can be powered off independently", async (t) => {
  const extra = { ...machine, name: "runtimes/fragua-2", gpu: "L4", rate: { low: 1.5, high: 1.9 } };
  const calls = await open(t, {
    machines: () => [machine, extra, { ...machine, name: "runtimes/notebook", ours: false }], power_off: () => {},
  });
  await until(() => find(".extra button") && find("textarea"));
  assert.match(find(".extra").textContent, /1,5–1,9/);
  assert.equal(document.querySelectorAll(".other button").length, 1);
  find(".extra button").click();
  await until(() => !find(".extra") && find("textarea"));
  assert.deepEqual(calls("power_off"), [{ machine: extra.name }]);
  assert.equal(calls("stop").length, 0);
  assert.match(find("header").textContent, /T4/);
});

test("the balanced T4 default and the shortcuts never start a machine by themselves", async (t) => {
  const calls = await open(t, {
    machines: () => [], catalog: () => [catalog[0], { ...catalog[1], id: "qwen3.5-9b", name: "Qwen3.5 9B" }, catalog[1]],
  });
  await until(() => find(".profiles button"));
  assert.match(find(".profiles [aria-pressed=true]").textContent, /Qwen3.5 9B/);
  find(".profiles button").click();
  await until(() => find(".models input").checked);
  assert.equal(calls("power_on").length, 0);
});

test("an unsent draft is stored locally and removed when erased", async (t) => {
  await open(t, {});
  await until(() => find("textarea"));
  edit("unsent");
  await until(() => localStorage.getItem("fragua.draft.new") === "unsent");
  edit("");
  await until(() => localStorage.getItem("fragua.draft.new") === null);
});

test("drafts survive chat switches and late reads cannot replace the chosen chat", async (t) => {
  let finish;
  await open(t, {
    chats: () => [{ id: "x", title: "X" }, { id: "y", title: "Y" }],
    open_chat: ({ id }) => {
      const read = { id, turns: [{ role: "user", content: id }] };
      return id === "x" ? new Promise((resolve) => { finish = () => resolve(read); }) : read;
    },
  });
  await until(() => find("textarea") && find("nav li button"));
  edit("unpublished");
  await sleep(0);
  find("nav li button").click();
  await until(() => finish);
  find("nav li:nth-child(2) button").click();
  await until(() => find(".mine"));
  finish();
  await sleep(20);
  assert.equal(find(".mine").textContent, "y");
  find(".new").click();
  await until(() => find("textarea").value === "unpublished");
});

test("large conversations render in chunks and regeneration preserves the original chat", async (t) => {
  const rows = Array.from({ length: 82 }, (_, i) => ({ role: i % 2 ? "assistant" : "user", content: String(i) }));
  const calls = await open(t, {
    chats: () => [{ id: "x", title: "original" }],
    open_chat: () => ({ id: "x", turns: rows }),
    chat: ({ turns }) => ({ id: "y", title: "branch", updated: 100, turns: [...turns, { role: "assistant", content: "new" }] }),
  });
  await until(() => find("nav li button"));
  find("nav li button").click();
  await until(() => find(".older") && find(".branch"));
  assert.equal(document.querySelectorAll("article").length, 40);
  find(".older").click();
  await until(() => document.querySelectorAll("article").length === 80);
  find(".branch").click();
  await until(() => calls("chat").length && document.querySelectorAll("nav li").length === 2);
  assert.equal(calls("chat")[0].id, null);
  assert.deepEqual(calls("chat")[0].turns, rows.slice(0, -1));
  assert.equal(calls("chats").length, 1);
});

async function photoTool(t, offers) {
  const words = { name: "Tool", about: "", steps: {}, errors: {}, notes: {} };
  const calls = await open(t, {
    machines: () => [], offers,
    plugin_list: () => [{ id: "tool", memory: 15, accept: ["png"], result: "r.stl", options: [], es: words, en: words, license: "" }],
  });
  await until(() => find(".tools button:enabled"));
  find(".tools button").click();
  await until(() => find(".photo input"));
  return { calls, pick() {
    const input = find(".photo input");
    Object.defineProperty(input, "files", { value: [new window.File(["x"], "x.png")] });
    input.dispatchEvent(new Event("change", { bubbles: true }));
  } };
}

test("a tool explains missing offers and shows GPU and maximum time even at an unknown rate", async (t) => {
  let available = false;
  const { pick } = await photoTool(t, () => available ? [{ ...offer, spec: { accelerator: "H100" }, rate: null }] : []);
  pick();
  await until(() => find(".tool form .row button:nth-child(2)"));
  assert.equal(find(".tool form .go").disabled, true);
  assert.match(find(".tool form .note").textContent, /suficiente memoria/);
  available = true;
  find(".tool form .row button:nth-child(2)").click();
  await until(() => find(".tool form .go:enabled"));
  assert.match(find(".tool form .note").textContent, /H100.*45 minutos.*tarifa/);
});

test("an invalid photo cannot trigger a paid start", async (t) => {
  const { calls, pick } = await photoTool(t, () => [offer]);
  window.createImageBitmap = async () => { throw Error("bad photo"); };
  pick();
  await until(() => find("[role=alert]"));
  assert.match(find("[role=alert]").textContent, /abrir la imagen/);
  assert.equal(find(".tool form .go"), null);
  assert.equal(calls("power_on").length, 0);
});

function enter(input, value) {
  Object.getOwnPropertyDescriptor(window.HTMLInputElement.prototype, "value").set.call(input, value);
  input.dispatchEvent(new Event("input", { bubbles: true }));
}

test("search, rename, export and reopen an interrupted conversation offline", async (t) => {
  const calls = await open(t, {
    account: () => ({ signed_in: false, has_client: true }),
    chats: () => [{ id: "1", title: "One" }, { id: "2", title: "Two" }],
    open_chat: ({ id }) => ({ id, incomplete: true, turns: [{ role: "assistant", content: "partial" }] }),
    rename_chat: ({ id, title }) => [{ id, title }],
    export_chat: () => ({ path: "Documents/Two notes.json" }),
  });
  await until(() => find("nav input[type=search]"));
  enter(find("nav input[type=search]"), "TWO");
  await until(() => document.querySelectorAll("nav li").length === 1);
  find("nav li button").click();
  await until(() => find(".chat-tools button") && find(".full"));
  assert.match(find(".full").textContent, /interrumpió/);
  find(".chat-tools button").click();
  await until(() => find(".chat-tools form input"));
  enter(find(".chat-tools form input"), "Two notes");
  await sleep(0);
  find(".chat-tools form button").click();
  await until(() => find("nav li button").textContent === "Two notes");
  find(".chat-tools button:nth-child(2)").click();
  await until(() => find(".chat-tools [role=status]"));
  assert.match(find(".chat-tools [role=status]").textContent, /Two notes.json/);
  assert.deepEqual(calls("rename_chat"), [{ id: "2", title: "Two notes" }]);
  assert.deepEqual(calls("export_chat"), [{ id: "2" }]);
  assert.equal(calls("machines").length, 0);
});

test("the usage log stores measured stages and estimates, without the chat", async (t) => {
  await open(t, {
    machines: () => [{ ...machine, rate: offer.rate }],
    status: () => ({ stage: "ready", on_minutes: 30, model: "large", download_seconds: 9, load_seconds: 5, warm_seconds: 2, cuda_source: "device" }),
  });
  await until(() => find(".usage-dialog article"));
  await until(() => JSON.parse(localStorage.getItem("fragua.usage.v1") ?? "[]").length > 0);
  const row = JSON.parse(localStorage.getItem("fragua.usage.v1"))[0];
  assert.equal(row.cost, 0.6);
  assert.equal(row.load, 5);
  assert.equal(row.task, "large");
  assert.equal("turns" in row, false);
  assert.equal(find(".usage-controls button:last-child").disabled, true);
  find(".usage-controls button").click();
  await until(() => localStorage.getItem("fragua.usage.v1") === "[]");
});

test("the usage log records the time to first text and throughput without saving message text", async (t) => {
  await open(t, {
    status: () => ({ stage: "ready", model: "large", on_minutes: 2, off_in_minutes: 18 }),
    chat: ({ turns, on }) => {
      on.onmessage({ kind: "text", text: "sample-response" });
      on.onmessage({ kind: "done", tokens: 2, per_second: 23.5, full: false });
      return { id: "test", title: "sample-question", updated: 123,
        turns: [...turns, { role: "assistant", content: "sample-response" }] };
    },
  });
  await until(() => find("textarea"));
  edit("sample-question");
  await until(() => find(".write .go:enabled"));
  find(".write .go").click();
  await until(() => JSON.parse(localStorage.getItem("fragua.usage.v1") ?? "[]")[0]?.speed === 23.5);
  const saved = localStorage.getItem("fragua.usage.v1");
  assert.ok(JSON.parse(saved)[0].first >= 0);
  assert.doesNotMatch(saved, /sample-question|sample-response/);
});

test("optional power-off waits for the verified job to be saved", async (t) => {
  const words = { name: "Tool", about: "", steps: {}, errors: {}, notes: {} };
  const order = [];
  const calls = await open(t, {
    machines: () => [], power_on: () => machine, run_plugin: () => "mine",
    plugin_list: () => [{ id: "tool", memory: 15, accept: ["png"], result: "piece.stl", options: [], es: words, en: words, license: "" }],
    status: () => ({ stage: "done", plugin: "tool", job: "mine", result: { sha256: "test", report: {} } }),
    save_result: () => { order.push("save"); return { path: "Downloads/piece.stl" }; },
    read_saved: () => new ArrayBuffer(2),
    stop: () => {}, power_off: () => { order.push("off"); },
  });
  await until(() => find(".tools button:enabled"));
  find(".tools button").click();
  await until(() => find(".tool input[type=file]"));
  const input = find(".tool input[type=file]");
  const file = new window.File(["x"], "x.png");
  file.arrayBuffer = async () => new ArrayBuffer(1);
  Object.defineProperty(input, "files", { value: [file] });
  input.dispatchEvent(new Event("change", { bubbles: true }));
  await until(() => find(".tool form .go:enabled"));
  const toggle = find(".tool form label.note input");
  assert.equal(toggle.checked, false);
  toggle.click();
  find(".tool form .go").click();
  await until(() => calls("power_off").length);
  assert.deepEqual(order, ["save", "off"]);
});

test("STL history keeps measurements only and warns when preview is unavailable", async (t) => {
  const words = { name: "Tool", about: "", steps: {}, errors: {}, notes: {} };
  const calls = await open(t, {
    plugin_list: () => [{ id: "tool", memory: 15, accept: ["png"], result: "piece.stl", options: [], es: words, en: words, license: "" }],
    status: () => ({ stage: "done", plugin: "tool", job: "first", result: { sha256: "test", report: { size_mm: [20, 20, 70] } } }),
    save_result: () => ({ path: "Downloads/piece.stl" }),
    read_saved: () => new ArrayBuffer(2),
  });
  await until(() => find(".pieces") && find(".viewer[hidden]"));
  assert.match(find(".tool [role=status]").textContent, /vista 3D/);
  assert.deepEqual(calls("save_result"), [{ machine: machine.name, name: "piece.stl", sha256: "test", job: "first" }]);
  assert.deepEqual(JSON.parse(localStorage.getItem("fragua.recent-stl.v1")), [{ path: "Downloads/piece.stl", size: [20, 20, 70] }]);
  window.confirm = () => true;
  find(".pieces button").click();
  await until(() => !find(".pieces"));
  assert.equal(localStorage.getItem("fragua.recent-stl.v1"), null);
  assert.equal(calls("save_result").length, 1);
});

test("the model browser discloses estimated memory and reduced context", async (t) => {
  await open(t, {
    machines: () => [],
    find_models: () => ({ repos: [], files: { license: "MIT", chat: true, models: [
      { ...catalog[1], memory_estimated: true, context_reduced: true, context: 2048 },
    ] } }),
  });
  await until(() => find(".add input"));
  find(".add summary").click();
  enter(find(".add input"), "model");
  await until(() => find(".add form button:enabled"));
  find(".add form button").click();
  await until(() => find(".add .modelEstimate"));
  assert.match(find(".add li").textContent, /Memoria estimada.*15 GB.*Contexto reducido.*2048/);
});

// --- files and photos

const paper = (text) => `%PDF-1.4
1 0 obj<</Type/Catalog/Pages 2 0 R>>endobj
2 0 obj<</Type/Pages/Kids[3 0 R]/Count 1>>endobj
3 0 obj<</Type/Page/Parent 2 0 R/MediaBox[0 0 300 200]/Contents 4 0 R/Resources<</Font<</F1 5 0 R>>>>>>endobj
4 0 obj<</Length ${text.length + 31}>>stream
BT /F1 12 Tf 20 100 Td (${text}) Tj ET
endstream endobj
5 0 obj<</Type/Font/Subtype/Type1/BaseFont/Helvetica/Encoding/WinAnsiEncoding>>endobj
trailer<</Root 1 0 R>>`;

/** The browser parts that jsdom lacks: it does not draw, and its files cannot be read this way. */
function files() {
  globalThis.Blob = window.Blob;
  window.Blob.prototype.arrayBuffer ??= function () {
    return new Promise((done) => {
      const reader = new window.FileReader();
      // From jsdom's own realm to the one of the app, as in a browser there is only one.
      reader.onload = () => done(new Uint8Array(new window.Uint8Array(reader.result)).buffer);
      reader.readAsArrayBuffer(this);
    });
  };
  const drawn = [];
  window.createImageBitmap = async (f) => {
    if (f.name.startsWith("bad")) throw new Error("not an image");
    return { width: 4000, height: 1000, close() {} };
  };
  window.HTMLCanvasElement.prototype.getContext = () => ({ fillRect() {}, drawImage: (_, ...at) => drawn.push(at) });
  window.HTMLCanvasElement.prototype.toBlob = (done, type) => done(new window.Blob([new window.Uint8Array([255, 216, 255])], { type }));
  return drawn;
}
const file = (name, body, type = "") => new window.File([body], name, { type });
function choose(...all) {
  const input = find(".write input[type=file]");
  Object.defineProperty(input, "files", { configurable: true, value: all });
  input.dispatchEvent(new Event("change", { bubbles: true }));
}
const chips = () => [...document.querySelectorAll(".chips li")].map((li) => `${li.querySelector("b").textContent}: ${li.querySelector("small").textContent}`);
const seeing = { status: () => ({ stage: "ready", model: "large", sees: true, off_in_minutes: 10 }) };

test("text, a PDF and a photo go with the question, and come back if it fails", async (t) => {
  let failed = false;
  const calls = await open(t, {
    ...seeing,
    add_photo: () => "f".repeat(64),
    photo: () => new window.Uint8Array([255, 216, 255]).buffer,
    chat: ({ turns }) => {
      if (!failed) {
        failed = true;
        throw { code: "too_long", detail: "" };
      }
      return { id: "new", turns: [...turns, { role: "assistant", content: "ok" }] };
    },
  });
  const drawn = files();
  await until(() => find("textarea"));
  choose(file("a.csv", new window.Uint8Array([0x61, 0xf1, 0x6f])), file("b.pdf", paper("Total: 1250 pesos")), file("c.png", "x", "image/png"));
  await until(() => find("[aria-busy=true]"));
  assert.equal(find(".write .go").disabled, true, "still reading");
  await until(() => chips().length === 3 && !find("[aria-busy=true]"));
  assert.deepEqual(chips(), ["a.csv: Texto", "b.pdf: 1 página", "c.png: Foto"]);
  assert.deepEqual(drawn, [[0, 0, 2048, 512]], "a photo travels with fewer pixels and the same shape");
  edit("how much?");
  await until(() => find("textarea").value === "how much?");
  find(".write .go").click();
  await until(() => find("[role=alert]") && chips().length === 3);
  assert.equal(find("textarea").value, "how much?");
  find(".write .go").click();
  await until(() => find(".its") && find(".picture img"));
  assert.equal(chips().length, 0);
  assert.deepEqual(calls("chat")[1].turns, [{
    role: "user", content: "how much?",
    files: [{ name: "a.csv", text: "año" }, { name: "b.pdf", text: "[p. 1]\nTotal: 1250 pesos" }],
    photos: [{ name: "c.png", sha256: "f".repeat(64) }],
  }]);
  assert.match(find(".picture img").src, /^data:image\/jpeg/);
  assert.equal(document.querySelectorAll("details.attachedFile").length, 2);

  // The same question in another chat takes its files along.
  find(".branch").click();
  await until(() => calls("chat").length === 3);
  assert.deepEqual(calls("chat")[2].turns, calls("chat")[1].turns);
  assert.equal(calls("add_photo").length, 2, "one for each time it was written, none to regenerate");
});

test("a photo waits for a model that can see it, and a document alone is a question", async (t) => {
  const calls = await open(t, {
    status: () => ({ stage: "ready", model: "large", sees: false, off_in_minutes: 10 }),
    chat: ({ turns }) => ({ id: "new", turns: [...turns, { role: "assistant", content: "ok" }] }),
  });
  files();
  await until(() => find("textarea"));
  const event = (name, dataTransfer) => window.dispatchEvent(Object.assign(new Event(name, { cancelable: true }), { dataTransfer }));
  await until(() => !event("dragover", { types: ["Files"] }) && find(".write.over"));
  assert.equal(event("drop", { types: ["Files"], files: [file("c.png", "x", "image/png"), file("notes.md", "one")] }), false, "the window must not open it");
  await until(() => chips().length === 2 && !find("[aria-busy=true]"));
  assert.equal(find(".write.over"), null);
  assert.match(find(".write [role=status]").textContent, /no ve fotos/);
  assert.equal(find(".write .go").disabled, true);
  find(".chips button").click();
  await until(() => !find(".write .go").disabled);
  find(".write .go").click();
  await until(() => find(".its"));
  assert.deepEqual(calls("chat")[0].turns, [{ role: "user", content: "", files: [{ name: "notes.md", text: "one" }] }]);
  assert.equal(find(".mine"), null, "there are no words to show");
});

test("what cannot be read is said by its name, and nothing is sent", async (t) => {
  await open(t, seeing);
  files();
  await until(() => find("textarea"));
  for (const [bad, words] of [
    [file("w.docx", "PK\u0003\u0004\0\0"), /w\.docx: .*Word o Excel/], [file("empty.txt", ""), /empty\.txt: No se pudo leer/],
    [file("scan.pdf", paper("")), /scan\.pdf: .*escaneado/], [file("broken.pdf", "%PDF-1.7 x"), /broken\.pdf: No se pudo leer/],
    [file("bad.jpg", "x", "image/jpeg"), /bad\.jpg: No se pudo abrir la imagen/], [file("long.txt", "a".repeat(400_001)), /long\.txt: .*demasiado largo/],
  ]) {
    choose(bad);
    await until(() => words.test(find("[role=alert]")?.textContent ?? ""));
    assert.equal(chips().length, 0);
  }
  choose(...Array.from({ length: 10 }, (_, i) => file(`${i}.txt`, "x")));
  await until(() => chips().length === 8 && /hasta 8/.test(find("[role=alert]")?.textContent ?? ""));

  // A copy from Excel brings a picture of the cells: the text is what is wanted.
  for (const li of document.querySelectorAll(".chips button")) li.click();
  await until(() => !chips().length);
  const paste = (types) => find("textarea").dispatchEvent(Object.assign(new Event("paste", { bubbles: true, cancelable: true }), {
    clipboardData: { types, files: [file("image.png", "x", "image/png")] } }));
  assert.equal(paste(["text/plain", "Files"]), true);
  assert.equal(paste(["Files"]), false);
  await until(() => chips()[0] === "image.png: Foto");
});

test("a file dropped on another screen does not replace the app", async (t) => {
  await open(t, { machines: () => [] });
  await until(() => find(".launch"));
  const drop = (types) => window.dispatchEvent(Object.assign(new Event("drop", { cancelable: true }), { dataTransfer: { types, files: [] } }));
  assert.equal(drop(["Files"]), false);
  assert.equal(drop(["text/plain"]), true);
});

test("attachments stay with their chat", async (t) => {
  await open(t, { ...seeing, chats: () => [{ id: "old", title: "old", updated: 1 }], open_chat: () => ({ id: "old", turns: [{ role: "user", content: "before" }] }) });
  files();
  await until(() => find("nav li button") && find("textarea"));
  choose(file("a.txt", "one"));
  find("nav li button").click();
  await until(() => find(".mine"));
  assert.equal(chips().length, 0);
  find("nav > button").click();
  await until(() => !find(".mine"));
  await until(() => chips()[0] === "a.txt: Texto");
});
