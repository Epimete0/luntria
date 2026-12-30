// A pretend Colab for development: same API, but the "machine" is a Jupyter server
// of yours. Nothing is billed. See docs/DESARROLLO.md.
//   node dev/fake-colab.mjs http://127.0.0.1:8899 <jupyter token>
import http from "node:http";
import net from "node:net";

const [jupyter = "http://127.0.0.1:8899", secret = ""] = process.argv.slice(2);
const target = new URL(jupyter);
const PORT = 8790;
const on = new Map();
const specs = ["NONE", "T4", "L4", "A100", "G4"].map((accelerator) => ({
  key: { variant: accelerator === "NONE" ? "VARIANT_CPU" : "VARIANT_GPU", accelerator, shape: "SHAPE_STANDARD" },
  eligible: true,
}));

const server = http.createServer(async (req, res) => {
  const url = new URL(req.url, `http://127.0.0.1:${PORT}`);
  const say = (v, code = 200) => res.writeHead(code, { "content-type": "application/json" }).end(JSON.stringify(v));
  // Two things the real one does, and that an easy imitation hides.
  if (req.method === "POST" && !("content-length" in req.headers) && !("transfer-encoding" in req.headers)) return say({}, 411);
  const machine = /^\/(api|files)\//.test(url.pathname);
  if (machine && !on.size) return; // a machine that is off does not refuse: it goes silent
  if (machine) {
    if (req.headers["x-colab-runtime-proxy-token"] !== "dev") return say({}, 404);
    const up = http.request(new URL(req.url, target), { method: req.method, headers: { ...req.headers, host: target.host, authorization: `token ${secret}` } },
      (r) => { res.writeHead(r.statusCode, r.headers); r.pipe(res); });
    up.on("error", () => say({}, 502));
    return req.pipe(up);
  }
  let body = "";
  for await (const d of req) body += d;
  if (url.pathname === "/authorize") {
    const back = new URL(url.searchParams.get("redirect_uri"));
    back.search = new URLSearchParams({ code: "dev", state: url.searchParams.get("state") });
    return res.writeHead(302, { location: back }).end();
  }
  if (url.pathname === "/token")
    return say({ access_token: "dev", refresh_token: "dev", expires_in: 3600, scope: "https://www.googleapis.com/auth/colaboratory" });
  const path = url.pathname.replace("/v1beta/", "");
  if (path === "subscription") return say({ tier: "SUBSCRIPTION_TIER_PRO" });
  if (path === "runtimespecs") return say({ runtimeSpecs: specs });
  if (path === "runtimes" && req.method === "GET") return say({ runtimes: [...on.values()] });
  if (path === "runtimes") {
    const name = `runtimes/${url.searchParams.get("runtimeId")}`;
    on.set(name, { name, ...JSON.parse(body), connectionInfo: { url: `http://127.0.0.1:${PORT}`, token: "dev", expireTime: new Date(Date.now() + 36e5).toISOString() } });
    return say({ name: "operations/dev", done: false });
  }
  if (path === "operations/dev") return say({ name: path, done: true, response: {} });
  if (req.method === "DELETE") return on.delete(path), say({});
  // The guard on the machine calls this to power it off.
  if (url.pathname === "/unassign") return on.clear(), console.log("powered off by the guard"), say({});
  return on.has(path) ? say(on.get(path)) : say({ error: { code: 404, message: "not found" } }, 404);
});

server.on("upgrade", (req, sock, head) => {
  if (!on.size) return;
  const up = net.connect(target.port, target.hostname, () => {
    const h = { ...req.headers, host: target.host, authorization: `token ${secret}` };
    up.write(`GET ${req.url} HTTP/1.1\r\n${Object.entries(h).map(([k, v]) => `${k}: ${v}\r\n`).join("")}\r\n`);
    up.write(head);
    sock.pipe(up).pipe(sock);
  });
  up.on("error", () => sock.destroy());
  sock.on("error", () => up.destroy());
});
server.listen(PORT, "127.0.0.1", () => console.log(`FRAGUA_DEV_SERVER=http://127.0.0.1:${PORT}`));
