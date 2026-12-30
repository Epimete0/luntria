// Makes the installers: `npm run package` in `app`. On Windows a setup .exe; on Linux a .deb and an AppImage.
// The `fragua` command goes inside, next to the app, so an AI agent finds it on any computer that has Fragua.
import { execFileSync } from "node:child_process";
import { constants, copyFileSync, mkdirSync, rmSync } from "node:fs";
import { join, resolve } from "node:path";

const root = resolve(import.meta.dirname, "..");
const tauri = join(root, "app", "src-tauri");
const run = (cmd, args, cwd) => execFileSync(cmd, args, { cwd, stdio: "inherit" });

const host = execFileSync("rustc", ["-vV"]).toString().match(/host: (\S+)/)[1];
const exe = host.includes("windows") ? ".exe" : "";
const target = process.env.CARGO_TARGET_DIR ?? join(root, "target");

run("cargo", ["build", "--release", "--locked", "-p", "fragua"], root);
const bin = join(tauri, "bin");
mkdirSync(bin, { recursive: true });
const sidecar = join(bin, `fragua-${host}${exe}`);
copyFileSync(join(target, "release", `fragua${exe}`), sidecar, constants.COPYFILE_EXCL);

// Only here, and not in tauri.conf.json: with it there, nothing compiles until that file exists.
const extra = JSON.stringify({ bundle: { externalBin: ["bin/fragua"] } });
const cli = join(root, "app", "node_modules", "@tauri-apps", "cli", "tauri.js");
try {
  run(process.execPath, [cli, "build", "--config", extra, ...process.argv.slice(2)], join(root, "app"));
} finally {
  rmSync(sidecar, { force: true });
}
console.log(`\nInstaladores en ${join(target, "release", "bundle")}`);
