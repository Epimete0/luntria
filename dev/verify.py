"""Cross-platform release checks, using only an isolated home and local simulators."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import tomllib

ROOT = Path(__file__).resolve().parents[1]
APP = ROOT / "app"


def version():
    with (ROOT / "Cargo.toml").open("rb") as f:
        expected = tomllib.load(f)["workspace"]["package"]["version"]
    for path in (APP / "package.json", APP / "package-lock.json", APP / "src-tauri" / "tauri.conf.json"):
        if json.loads(path.read_text(encoding="utf-8"))["version"] != expected:
            raise ValueError(f"version mismatch in {path}")
    return expected


def verify():
    with tempfile.TemporaryDirectory() as empty:
        env = dict(os.environ, FRAGUA_HOME=empty, CARGO_NET_OFFLINE="true")
        env.pop("FRAGUA_DEV_SERVER", None)

        def run(*cmd, cwd=ROOT):
            print("+", *cmd, flush=True)
            subprocess.run(cmd, cwd=cwd, env=env, check=True)

        run("cargo", "test", "--workspace", "--locked")
        run("cargo", "clippy", "--workspace", "--all-targets", "--locked", "--", "-D", "warnings")
        run(sys.executable, "remote/test_engine.py")
        run(sys.executable, "plugins/foto-a-stl/test_program.py")
        run("npm.cmd" if os.name == "nt" else "npm", "test", cwd=APP)


def hashes(release):
    paths = ["programa/Fragua.exe", "programa/comando/fragua.exe",
             f"instaladores/Fragua_{release}_x64-setup.exe"]
    for path in paths:
        with (ROOT / path).open("rb") as src:
            print(hashlib.file_digest(src, "sha256").hexdigest(), " " + path)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--hashes", action="store_true", help="only list SHA-256 of the Windows artifacts")
    args = parser.parse_args()
    release = version()
    if args.hashes:
        hashes(release)
    else:
        print("Fragua", release)
        verify()
