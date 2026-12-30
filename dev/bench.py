"""Offline CPU benchmark on Linux. Supply the pinned llama.cpp CPU tarball and Qwen3 test GGUF."""
import argparse
import hashlib
import importlib.util
import json
import shutil
import socket
import statistics
import tempfile
import time
from pathlib import Path

REMOTE = Path(__file__).resolve().parents[1] / "remote"
PROMPTS = (
    "Explica en dos frases por qué hay estaciones en la Tierra.",
    "Explícalo ahora para un niño.",
    "Escribe una lista numerada de doce meses.",
)


def check(path, sha):
    with path.open("rb") as f:
        if hashlib.file_digest(f, "sha256").hexdigest() != sha:
            raise ValueError(f"checksum mismatch: {path}")


def prepare(script, root, archive):
    spec = importlib.util.spec_from_file_location("engine", script)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    check(archive, module.BUILDS["cpu"][0][1])
    module.ROOT = str(root)
    for key in ("LOG", "WORKER", "BEAT", "STATE", "TALKS", "GUARD"):
        setattr(module, key, str(root / key))
    module.gpu = dict
    original = module.question

    def fixed(messages, think, **options):
        if "stream_options" in options:
            options.update(seed=123, temperature=0, max_tokens=48)
        return original(messages, think, **options)

    module.question = fixed
    home = root / f"llama-{module.TAG}-cpu"
    if not home.exists():
        shutil.unpack_archive(archive, home, "gztar", filter="data")

    def offline(url, path, *_):
        if not Path(path).is_file():
            raise RuntimeError("unexpected download")

    module.fetch = offline
    return module


def measure(engine):
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        engine.PORT = sock.getsockname()[1]
    messages, first, speeds = [], [], []
    try:
        start = time.perf_counter()
        engine.work()
        load = time.perf_counter() - start
        state = engine.read(engine.STATE, {})
        if state.get("stage") != "ready":
            raise RuntimeError(state)
        for prompt in PROMPTS:
            messages.append(dict(role="user", content=prompt))
            events = []
            engine.say = lambda value: events.append((time.perf_counter(), value))
            start = time.perf_counter()
            engine.chat(dict(id="talk-0001", messages=messages, think=False))
            first.append(next(t - start for t, v in events if v["kind"] == "text"))
            speeds.append(events[-1][1]["per_second"])
            answer = "".join(v["text"] for _, v in events if v["kind"] == "text")
            messages.append(dict(role="assistant", content=answer))
        return load, first, speeds
    finally:
        engine.stop()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("archive", type=Path)
    parser.add_argument("model", type=Path)
    parser.add_argument("--baseline", type=Path, help="Trusted previous engine.py from this project")
    args = parser.parse_args()
    model = next(m for m in json.loads((REMOTE / "models.json").read_text(encoding="utf8")) if m["id"] == "prueba")
    check(args.model, model["sha256"])
    with tempfile.TemporaryDirectory() as folder:
        root = Path(folder)
        dest = root / "models" / model["revision"]
        dest.mkdir(parents=True)
        shutil.copyfile(args.model, dest / model["file"])
        (root / "model.json").write_text(json.dumps(model), encoding="utf8")
        scripts = ([args.baseline] if args.baseline else []) + [REMOTE / "engine.py"]
        engines = [prepare(script, root, args.archive) for script in scripts]
        samples = [[] for _ in scripts]
        for i in range(3):
            for index in (range(len(scripts)) if i % 2 == 0 else reversed(range(len(scripts)))):
                sample = measure(engines[index])
                samples[index].append(sample)
                print(scripts[index].name, json.dumps(sample), flush=True)
        for script, rows in zip(scripts, samples):
            print(script.name, json.dumps({
                "ready_seconds": statistics.median(r[0] for r in rows),
                "first_text_seconds": statistics.median(t for r in rows for t in r[1]),
                "tokens_per_second": statistics.median(t for r in rows for t in r[2]),
            }))


if __name__ == "__main__":
    main()
