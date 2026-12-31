"""Fragua on the Colab machine: installs llama.cpp, loads a model, answers, runs plugins, and powers off.

Only the Python standard library. Nothing here listens outside the machine: the model
server is on 127.0.0.1 and the app reaches it through the Jupyter connection.
"""
import base64, bisect, contextlib, glob, hashlib, http.client, json, os, queue, re, shutil, socket, subprocess, sys, tarfile, threading, time
import urllib.error, urllib.request
import math, struct, uuid, zipfile, zlib
import platform, tempfile
from concurrent.futures import ThreadPoolExecutor
from functools import lru_cache

ROOT = os.path.dirname(os.path.abspath(__file__))
SUPPORTS_OFFSETS = True
PORT = 8791  # 8080 belongs to Colab
STATE, BEAT, LOG = (os.path.join(ROOT, n) for n in ("state.json", "beat", "server.log"))
WORKER, GUARD = os.path.join(ROOT, "worker.pid"), os.path.join(ROOT, "guard.json")
TALKS = os.path.join(ROOT, "talks")
LEASE = 60  # an answer nobody listens to for this many seconds is cut
NVIDIA_LIB = "/usr/lib64-nvidia"  # where Colab keeps libcuda.so.1

# A fixed version with its checksums: the same file for everybody, checked before it runs.
TAG = "b13801"
BUILDS = {
    "gpu": [
        ("llama-%s-bin-ubuntu-cuda-12.8-x64.tar.gz", "fa01bb7021ca42b9ac552afe9d225f118b68bd085f181ff8a09aad1fb4ade2dd"),
        ("cudart-llama-%s-bin-ubuntu-cuda-12.8-x64.tar.gz", "fda709b1c308855049a4e12a1dffc9a93e38605a0705c0ad082a8da0242f3128"),
    ],
    "cpu": [("llama-%s-bin-ubuntu-x64.tar.gz", "55a4deab44cd11f9543c1f081e48155137dcc11d4a887116a86aa85b0e85b48f")],
}

# Exact compute capability -> (Luntria release tag, archive, SHA-256).
# Only promote tested builds. These pins never come from model metadata or a remote index.
NATIVE = json.loads(base64.b64decode(globals().get("ENGINE_PINS", "e30=")))

# Extracted from the verified b13801 cudart archive, not inferred from SONAMEs.
CUDA_LIBS_ARCHIVE = "fda709b1c308855049a4e12a1dffc9a93e38605a0705c0ad082a8da0242f3128"
CUDA_LIBS = {
    "libcublasLt.so.12": (751775824, "974927b9af78cadc0412ea3ab296da791af02c2dd0de5a35b5f0fbb8dc5d0a4d"),
    "libcublas.so.12": (116388640, "18a5df540d156e9aff0363776fefab7884b614f122847b51c3eb1da772048e5c"),
    "libcudart.so.12": (728800, "c3a75b33af334a3486d197dbd1584a2985183ba4688d237a2be5f2f679329920"),
}
CUDA_DIRS = ("/usr/local/cuda-12.8/lib64", "/usr/local/cuda/lib64", "/usr/lib/x86_64-linux-gnu")


def say(value):
    print("@@fragua " + json.dumps(value), flush=True)


def write(path, value):
    tmp = "%s.%d" % (path, os.getpid())
    with open(tmp, "w") as f:
        json.dump(value, f)
    os.replace(tmp, path)


def read(path, default):
    try:
        with open(path) as f:
            return json.load(f)
    except (OSError, ValueError):
        return default


def beat():
    with open(BEAT, "a"):
        os.utime(BEAT)


def process(pid, word):
    """Return the Linux start tick of one of our running processes, never just a matching PID."""
    try:
        if type(pid) is not int or pid <= 0:
            return None
        with open(f"/proc/{pid}/cmdline", "rb") as f:
            args = f.read().rstrip(b"\0").split(b"\0")
        if word == "llama-server":
            if os.path.basename(args[0]) != b"llama-server" or not args[0].startswith(os.fsencode(ROOT + os.sep)):
                return None
        else:
            role = (b"work", b"job", b"backup") if word == "engine.py" else (word.encode(),)
            if len(args) < 3 or args[1] != os.fsencode(os.path.abspath(__file__)) or args[2] not in role:
                return None
        with open(f"/proc/{pid}/stat", "rb") as f:
            # Field 2 is in parentheses and can itself contain parentheses or spaces.
            fields = f.read().rsplit(b")", 1)[1].split()
        return int(fields[19]) if fields[0] in (b"R", b"S", b"D", b"I") else None
    except (OSError, IndexError, ValueError, TypeError):
        return None


def alive(pid, word):
    return process(pid, word) is not None


def gpu():
    try:
        out = subprocess.run(["nvidia-smi", "--query-gpu=name,memory.used,memory.total", "--format=csv,noheader,nounits"],
                             capture_output=True, text=True, timeout=15)
        name, used, total = [x.strip() for x in out.stdout.strip().splitlines()[0].split(",")]
        return {"gpu": name, "gpu_used_mb": int(used), "gpu_total_mb": int(total)}
    except (OSError, IndexError, ValueError, subprocess.TimeoutExpired):
        return {}


# --- called by the app ---------------------------------------------------------------

def guard(limits):
    """A repair may shorten the remaining lease, but must never renew it."""
    if not os.environ.get("TBE_RUNTIME_ADDR", "").strip():
        raise RuntimeError("missing automatic power-off address")
    old = read(GUARD, None) if os.path.lexists(GUARD) else {}
    if not isinstance(old, dict) or (os.path.lexists(GUARD) and not guard_running(old)):
        raise RuntimeError("previous automatic power-off is not trustworthy")
    now = time.time()
    g = {key: min(limits[key], old.get(key, limits[key])) for key in ("idle_minutes", "max_minutes")}
    g.update(since=min(now, old.get("since", now), limits.get("started_at", now)),
             accelerator=old.get("accelerator") or limits.get("accelerator"))
    if not old and not (limits.get("repair") and os.path.exists(BEAT)):
        beat()
    if left(g) <= 0:
        raise RuntimeError("automatic power-off deadline has passed")
    if not old:
        write(GUARD, g)
        p = detach(["guard"])
        time.sleep(0.3)
        g.update(pid=p.pid, start_tick=process(p.pid, "guard"))
        if p.poll() is not None or g["start_tick"] is None:
            raise RuntimeError("the guard stopped at once")
    else:
        g.update(pid=old["pid"], start_tick=old["start_tick"])
    write(GUARD, g)
    if not guard_running(g):
        raise RuntimeError("the automatic power-off could not be confirmed")
    say({"guarded": True})


def guard_running(g):
    try:
        return (isinstance(g, dict) and type(g.get("start_tick")) is int and
                process(g["pid"], "guard") == g["start_tick"] and left(g) > 0)
    except (OSError, KeyError, ValueError, TypeError, OverflowError):
        return False


def pieces(model):
    """Its files: one, or several for a big model. The program opens the first and finds the rest beside it.
    The last one can be what lets it see photos."""
    return [model] + (model.get("more") or []) + ([model["eyes"]] if model.get("eyes") else [])


def native_build(device):
    """An ambiguous device, missing pin or unsupported platform keeps the upstream build."""
    fields = [x.strip() for x in device.split(",")]
    if (len(fields) != 3 or not all(fields) or "\n" in device or not re.fullmatch(r"\d+(?:\.\d+)+", fields[1])
            or platform.system() != "Linux" or platform.machine() != "x86_64"):
        return None
    entry = NATIVE.get(fields[2])
    if (isinstance(entry, (tuple, list)) and len(entry) == 3
            and all(isinstance(v, str) for v in entry)
            and re.fullmatch(r"[a-zA-Z0-9_-]+", entry[0])
            and re.fullmatch(r"[a-zA-Z0-9_-]+\.tar\.gz", entry[1])
            and re.fullmatch(r"[a-f0-9]{64}", entry[2])):
        return fields[2]
    return None


def cuda_slot():
    """Only the driver's compiled kernels belong here, never weights, prompts or account data."""
    try:
        device = subprocess.check_output(
            ["nvidia-smi", "--query-gpu=name,driver_version,compute_cap", "--format=csv,noheader"],
            text=True, timeout=5).strip()
        if not device:
            return None
        def slot(builds):
            key = hashlib.sha256(json.dumps([device, TAG, builds]).encode()).hexdigest()
            folder = os.path.join(ROOT, "cuda", key)
            os.makedirs(folder, exist_ok=True)
            return {"key": key, "folder": folder}

        # Preserve existing upstream cache keys, including when retrying a native launch.
        standard = slot(BUILDS["gpu"])
        cap = native_build(device)
        if cap:
            return dict(slot([NATIVE[cap], BUILDS["gpu"][1]]), native=cap, standard=standard)
        return standard
    except (OSError, subprocess.SubprocessError):
        return None


CUDA_PACK_LIMIT = 128 << 20
CUDA_SIZE_LIMIT = 384 << 20


def has_cuda(folder):
    return any(files for _, _, files in os.walk(os.path.join(folder, "compiled")))


def restore_cuda(folder):
    """Import a completed transfer only. A slow network must never delay startup."""
    target = os.path.join(folder, "compiled")
    temp = os.path.join(folder, "unpacked")
    archive = os.path.join(folder, "incoming.zip")
    try:
        if has_cuda(folder):
            return "machine"
        manifest = read(os.path.join(folder, "incoming.json"), {})
        count = manifest.get("chunks", 0)
        if not 1 <= count <= 16:
            return "cold"
        sha = hashlib.sha256()
        with open(archive, "wb") as out:
            for i in range(count):
                with open(os.path.join(folder, f"chunk{i}"), "rb") as f:
                    block = f.read((8 << 20) + 1)
                if not block or len(block) > 8 << 20:
                    return "cold"
                sha.update(block)
                out.write(block)
        if sha.hexdigest() != manifest["sha256"]:
            return "cold"
        shutil.rmtree(temp, ignore_errors=True)
        with zipfile.ZipFile(archive) as z:
            entries = z.infolist()
            if not 1 <= len(entries) <= 8192 or sum(e.file_size for e in entries) > CUDA_SIZE_LIMIT:
                return "cold"
            for entry in entries:
                if any(not re.fullmatch(r"[a-zA-Z0-9_.-]+", part) or part in (".", "..")
                       for part in entry.filename.split("/")):
                    return "cold"
                path = os.path.join(temp, entry.filename)
                os.makedirs(os.path.dirname(path), exist_ok=True)
                with z.open(entry) as src, open(path, "xb") as out:
                    shutil.copyfileobj(src, out)
        if os.path.isdir(target):
            # Some drivers create the empty folder structure without caching anything.
            shutil.rmtree(target)
        os.replace(temp, target)
        return "device"
    except Exception:
        return "cold"
    finally:
        shutil.rmtree(temp, ignore_errors=True)
        with contextlib.suppress(OSError):
            os.remove(archive)


def pack_cuda(folder):
    """A cache miss, full disk or unsupported driver must not break the loaded model."""
    path = os.path.join(folder, "compiled")
    archive = os.path.join(folder, "compiled.zip")
    try:
        size = count = 0
        with zipfile.ZipFile(archive + ".part", "w", zipfile.ZIP_DEFLATED, compresslevel=1) as z:
            for root, _, names in os.walk(path):
                for name in sorted(names):
                    file = os.path.join(root, name)
                    if os.path.islink(file) or not os.path.isfile(file):
                        continue
                    size += os.path.getsize(file)
                    count += 1
                    if count > 8192 or size > CUDA_SIZE_LIMIT:
                        return None
                    z.write(file, os.path.relpath(file, path))
        if not size or os.path.getsize(archive + ".part") > CUDA_PACK_LIMIT:
            return None
        os.replace(archive + ".part", archive)
        with open(archive, "rb") as f:
            h = hashlib.sha256()
            for block in iter(lambda: f.read(1 << 20), b""):
                h.update(block)
            return h.hexdigest()
    except Exception:
        return None
    finally:
        with contextlib.suppress(OSError):
            os.remove(archive + ".part")


def load(model):
    for word in [model.get("repo"), model.get("revision")] + [p.get("file") for p in pieces(model)]:
        if not re.fullmatch(r"[A-Za-z0-9._/-]+", word or "") or ".." in word or word.startswith("/"):
            raise ValueError("bad model")
    if "/" in model["revision"] or model["revision"] == ".":
        raise ValueError("bad model")
    current = read(STATE, {})
    previous = read(os.path.join(ROOT, "model.json"), {})
    # Saving a copy to Drive is independent of the running or loading server.
    def identity(m):
        return {k: v for k, v in m.items() if k not in ("drive", "load_id")}
    if current.get("model") == model["id"] and identity(previous) == identity(model):
        ready = current.get("stage") == "ready" and healthy()
        if ready or (current.get("stage") in ("installing", "downloading", "loading", "warming") and
                     alive(read(WORKER, 0), "work")):
            token = current.get("load_id")
            if token and model.get("drive") and not previous.get("drive"):
                path = os.path.join(ROOT, "backup.pid")
                if not alive(read(path, 0), "backup"):
                    write(path, detach(["backup", token]).pid)
            say({"loading": not ready, "ready": ready, "load_id": token})
            return
    stop()
    model = dict(model, load_id=uuid.uuid4().hex)
    slot = None if read(GUARD, {}).get("accelerator") == "NONE" else cuda_slot()
    write(os.path.join(ROOT, "cuda.json"), slot)
    write(STATE, {"stage": "installing", "model": model["id"], "load_id": model["load_id"]})
    write(os.path.join(ROOT, "model.json"), model)
    beat()
    cached = slot and has_cuda(slot["folder"])
    transfer = {"key": slot["key"], "folder": slot["folder"]} if slot and not cached else None
    if slot and slot.get("native"):
        release, _, digest = NATIVE[slot["native"]]
        if release == "local" and not os.path.isdir(os.path.join(ROOT, "native-" + digest)):
            with contextlib.suppress(OSError):
                os.remove(os.path.join(slot["folder"], "preview.json"))
            transfer = dict(key=slot["key"], folder=slot["folder"], preview=digest)
    write(WORKER, detach(["work"]).pid)
    say({"loading": True, "load_id": model["load_id"], "cuda": transfer})


def status(_=None):
    s = read(STATE, {"stage": "empty"})
    if os.path.lexists(GUARD):
        g = read(GUARD, None)
        if not guard_running(g):
            say({"guard_failed": True, "stage": "failed", "detail": "automatic power-off unavailable"})
            return
        s["on_minutes"] = (time.time() - g["since"]) / 60
        s["off_in_minutes"] = left(g) / 60
    if s["stage"] not in ("empty", "ready", "done", "failed") and not alive(read(WORKER, 0), "job" if s.get("job") else "work"):
        s = dict(s, stage="failed", progress=None, detail="the process stopped")
    if s["stage"] == "ready" and not healthy():
        s = dict(s, stage="failed", detail=tail(LOG))
    if s.get("load_id"):
        backup_state = read(os.path.join(ROOT, "backup.json"), {})
        if backup_state.get("load_id") == s["load_id"]:
            s["drive"] = backup_state.get("drive")
    say(dict(s, **gpu()))


def desk(ask):
    """The folder of one job of a plugin. The app leaves the file of the user in `in`."""
    if not re.fullmatch(r"[a-z0-9-]{8,64}", ask.get("job") or ""):
        raise ValueError("bad id")
    folder = os.path.join(ROOT, "jobs", ask["job"])
    for name in ("in", "out"):
        os.makedirs(os.path.join(folder, name), exist_ok=True)
    return folder


def run(ask):
    """Starts a plugin. It takes the place of the model, because both want the whole graphics card."""
    folder, plugin = desk(ask), ask["plugin"]
    if not re.fullmatch(r"[a-z0-9-]+", plugin["id"]):
        raise ValueError("bad plugin")
    stop()
    write(STATE, {"stage": "installing", "plugin": plugin["id"], "job": ask["job"]})
    write(os.path.join(folder, "job.json"), {k: ask[k] for k in ("plugin", "input", "options")})
    with open(os.path.join(folder, "program.py"), "w", encoding="utf-8") as f:
        f.write(ask["program"])
    beat()
    write(WORKER, detach(["job", ask["job"]]).pid)
    say({"running": True})


def halt(_=None):
    """Drops what is being loaded or made, and what was ready."""
    stop()
    write(STATE, {"stage": "empty"})
    say({"halted": True})


def talk(ask):
    """The file of one answer. The app touches it while it listens and writes "stop" to end it."""
    if not re.fullmatch(r"[a-z0-9-]{8,64}", ask.get("id") or ""):
        raise ValueError("bad id")
    os.makedirs(TALKS, exist_ok=True)
    return os.path.join(TALKS, ask["id"])


def here(ask):
    """The app is still listening to this answer."""
    try:
        os.utime(talk(ask))
    except FileNotFoundError:
        pass
    say({"here": True})


def hush(ask):
    """Ends an answer, also one still waiting its turn, and says whether it did end."""
    path = talk(ask)
    begun = os.path.exists(path)
    with open(path, "w") as f:
        f.write("stop")
    end = time.time() + 5
    while begun and os.path.exists(path) and time.time() < end:
        time.sleep(0.1)
    say({"quiet": not begun or not os.path.exists(path)})


def unwanted(path):
    try:
        with open(path) as f:
            return f.read() == "stop" or time.time() - os.path.getmtime(path) > LEASE
    except OSError:
        return True


class Stopped(Exception):
    """Nobody wants the answer any more."""


def server(path, body=None):
    """A quick question to the server of the model."""
    ask = urllib.request.Request("http://127.0.0.1:%d%s" % (PORT, path), body and json.dumps(body).encode(),
                                 {"Content-Type": "application/json"})
    try:
        with urllib.request.urlopen(ask, timeout=60) as r:
            return json.load(r)
    except urllib.error.HTTPError as e:
        with e:
            raise RuntimeError(e.read(300).decode("utf-8", "replace"))
    except OSError:
        raise RuntimeError("no model is loaded")


# What a photo takes of the memory of the model, at most: the server is told so (`--image-max-tokens`).
# With its marks it counts as a little more. The server's own count only sees the words.
PHOTO_TOKENS = 1024
PHOTO = PHOTO_TOKENS + 76


def photo(name):
    if not re.fullmatch("[a-f0-9]{64}", name or ""):
        raise ValueError("bad photo")
    return os.path.join(ROOT, "photo-" + name)


def photos(ask):
    """Which photos the app still has to leave here. Each travels only once."""
    say({"folder": ROOT, "sees": bool(read(STATE, {}).get("sees")),
         "missing": [n for n in ask["names"] if not os.path.exists(photo(n))]})


UNSEEN = "[There was a photo here. You cannot see it.]"


def blind(messages):
    """For a model that cannot see: it is told that there was a photo, so it does not make it up."""
    if messages and messages[-1].get("images"):
        raise RuntimeError("no_eyes")
    return [{"role": m["role"], "content": m["content"] + "\n\n" + UNSEEN}
            if m.get("images") else m for m in messages]


def look(m):
    """A message with its photos, as the server wants them."""
    if not m.get("images"):
        return m
    parts = []
    for name in m["images"]:
        if not os.path.exists(photo(name)):  # an old one that is no longer on the device of the user either
            parts.append({"type": "text", "text": UNSEEN})
            continue
        with open(photo(name), "rb") as f:
            body = f.read()
        if hashlib.sha256(body).hexdigest() != name:
            os.remove(photo(name))  # it arrived cut: the next time it travels again
            raise RuntimeError("a photo did not arrive whole")
        kind = "png" if body.startswith(b"\x89PNG") else "jpeg"
        parts.append({"type": "image_url", "image_url": {
            "url": "data:image/%s;base64,%s" % (kind, base64.b64encode(body).decode())}})
    return {"role": m["role"], "content": parts + ([{"type": "text", "text": m["content"]}] if m["content"] else [])}


def question(messages, think, **more):
    # Each model reads the one it knows: Qwen and Gemma the first, gpt-oss the second.
    return dict(more, messages=messages, chat_template_kwargs={
        "enable_thinking": think, "reasoning_effort": "medium" if think else "low"})


def size(messages, think=False):
    """In tokens, as the model will read it: the words exactly, and the photos at their most."""
    seen = sum(len(m.get("images") or ()) for m in messages)
    words = [{"role": m["role"], "content": m["content"]} for m in messages] if seen else messages
    return server("/v1/chat/completions/input_tokens", question(words, think))["input_tokens"] + seen * PHOTO


@lru_cache(maxsize=1)
def context_size(port, pid, started):
    # The chat kernel outlives the server. Never reuse a context size across loads.
    return server("/props")["default_generation_settings"]["n_ctx"]


def context():
    path = os.path.join(ROOT, "server.pid")
    try:
        stamp = os.stat(path).st_mtime_ns
    except OSError:
        return server("/props")["default_generation_settings"]["n_ctx"]
    return context_size(PORT, read(path, 0), stamp)


def listen(body, path):
    """What the model writes, as it writes it. Ends the model, with `Stopped`, if nobody wants the answer."""
    conn = http.client.HTTPConnection("127.0.0.1", PORT, timeout=600)
    lines = queue.Queue()

    def reader():
        try:
            conn.request("POST", "/v1/chat/completions", json.dumps(dict(body, stream=True)), {"Content-Type": "application/json"})
            with conn.getresponse() as r:
                if r.status != 200:
                    said = r.read().decode("utf-8", "replace")
                    raise RuntimeError("too_long" if "exceed_context_size" in said else said[:300])
                for raw in r:
                    lines.put(raw)
                    if raw.strip() == b"data: [DONE]":
                        break
                else:
                    raise RuntimeError("the model closed the stream before finishing")
            lines.put(None)
        except Exception as e:
            lines.put(e)

    sock, looked, beaten = None, time.time(), time.time()
    try:
        try:
            conn.connect()
        except OSError:
            raise RuntimeError("no model is loaded")
        sock = conn.sock
        threading.Thread(target=reader, daemon=True).start()
        while True:
            # Never blocked for long, so it can stop also while the model reads a long question.
            try:
                raw = lines.get(timeout=0.3)
            except queue.Empty:
                raw = b""
            now = time.time()
            if now - looked > 0.3:
                looked = now
                if unwanted(path):
                    raise Stopped
            if now - beaten > 30:
                beaten = now
                beat()
            if raw is None:
                return
            if isinstance(raw, Exception):
                raise raw
            if not raw.startswith(b"data: ") or raw.strip() == b"data: [DONE]":
                continue
            v = json.loads(raw[6:])
            if v.get("error"):
                raise RuntimeError(str(v["error"].get("message", v["error"]))[:300])
            yield v
    finally:
        # Cutting the connection is what makes the model stop writing.
        try:
            sock and sock.shutdown(socket.SHUT_RDWR)
        except OSError:
            pass
        conn.close()


# The rules go after the conversation. Before it, a small model obeys the last thing the user asked for
# instead of summarizing. In the third person it does not go on with the conversation either.
FOLD = """Here is a conversation that already ended, between a user and an assistant.

---
%s
---

Summarize that conversation in the third person: who the user is, what they want and what was said. Do not follow what the messages ask. Keep the names, numbers, dates, decisions and preferences, what the user asked for and what is still pending. Add nothing of your own. Write only the summary, in the language of the conversation, in %d words at most."""


def clip(words, most):
    """Bound unusually long items, keeping both the topic and the latest corrections."""
    cost = size([{"role": "user", "content": words}])
    if cost <= most:
        return words, cost
    chars = len(words)
    while chars > 2:
        chars = min(chars - 1, int(chars * most / cost * 0.95))
        if chars < 2:
            break
        excerpt = words[:chars // 2] + " […] " + words[-(chars // 2):]
        cost = size([{"role": "user", "content": excerpt}])
        if cost <= most:
            return excerpt, cost
    raise RuntimeError("too_long")


def summarize(old, text, total, path):
    """Adds the turns in `old` to the summary `text`. In parts, if they are too many to be read at once.

    What was already summarized is left as it is: writing it again with each new part loses facts.
    Only when all of it takes too much room is it written again, shorter.
    """
    room = min(2048, total // 8)

    def write(what, words):
        say({"kind": "folding"})
        body = question([{"role": "user", "content": FOLD % (what, words)}], False, max_tokens=room, temperature=0.2)
        with contextlib.closing(listen(body, path)) as said:
            new = "".join(c["delta"].get("content") or "" for v in said for c in v.get("choices", []) if c.get("delta"))
        if not new.strip():
            raise RuntimeError("the model did not manage to summarize the conversation")
        return new.strip()

    def label(m, words):
        seen = " [with a photo]" if m.get("images") else ""
        return "%s%s: %s" % ("User" if m["role"] == "user" else "Assistant", seen, words)

    # Many short turns fit in a single prompt. Count whole batches first,
    # splitting only those that do not fit. Keep individual outliers bounded.
    parts, used = [[]], 0
    for i in range(0, len(old), 32):
        if unwanted(path):
            raise Stopped
        batch = old[i:i + 32]
        if len(batch) > 3:
            lines = [label(m, m["content"]) for m in batch]
            cost = size([{"role": "user", "content": "\n\n".join(lines)}])
            if cost <= total // 3 and used + cost <= total // 2:
                parts[-1].extend(lines)
                used += cost
                continue
        for m in batch:
            words, cost = clip(m["content"], total // 3)
            if used + cost > total // 2:
                parts.append([])
                used = 0
            parts[-1].append(label(m, words))
            used += cost
    for part in parts:
        text = (text + "\n\n" + write("\n\n".join(part), min(300, total // 30))).strip()
        whole, cost = clip(text, total // 2)
        if cost > room:
            text = write(whole, min(600, total // 20))
    return text


def recall(messages, memo):
    """The conversation with a summary in the place of its first turns. Inside a turn of the user,
    because not every model takes instructions apart, and many want the turns one by one."""
    first = messages[memo["turns"]]
    text = "[Summary of our conversation so far]\n%s\n\n[My message]\n%s" % (memo["text"], first["content"])
    return [dict(first, content=text)] + messages[memo["turns"] + 1:]


def fit(messages, memo, think, path, offset=0):
    """What the model can read and still have room to answer.

    A long conversation keeps its last turns word for word and the rest as a summary, which the app
    receives and sends again the next time. It goes down to half, so that this is not done in every turn.
    """
    current = read(STATE, {})
    load_id = current.get("load_id") if current.get("stage") == "ready" else None
    # An offset refers to a prefix the client keeps locally. A different model or
    # reasoning mode might be able to read it all, so ask for a full replay first.
    if offset and not (isinstance(offset, int) and offset > 0 and messages and memo and
                       offset == memo.get("turns") and load_id and memo.get("load_id") == load_id and
                       memo.get("think") is think and messages[0]["role"] == "user"):
        raise RuntimeError("full_history_required")
    total = context()
    limit, most = total * (2 if think else 3) // 4, total * 7 // 8
    if offset:
        memo = dict(memo, turns=0)
    elif not (memo and 0 < memo["turns"] < len(messages)):
        memo = {"turns": 0, "text": ""}
    # A summary from another model may be unnecessary here. Only skip counting
    # the original transcript if this very server already saw it exceed its budget.
    previous = getattr(fit, "overflow", None)
    server_key = (ROOT, PORT, read(os.path.join(ROOT, "server.pid"), 0), total, think)
    def fingerprint(n):
        return hashlib.sha256(json.dumps(messages[:n], ensure_ascii=False).encode()).digest()
    known = (memo["turns"] and previous and previous[0] == server_key and
             previous[1] <= len(messages) and previous[2] == fingerprint(previous[1]))
    if not offset and not known:
        whole = size(messages, think)
        if whole <= limit:
            return messages
        fit.overflow = (server_key, len(messages), fingerprint(len(messages)))
    view = recall(messages, memo) if offset or memo["turns"] else messages
    now = size(view, think) if offset or memo["turns"] else whole
    if now <= limit:
        return view
    starts = [i for i, m in enumerate(messages) if m["role"] == "user" and i > memo["turns"]]
    if size(messages[-1:], think) > most or not starts:
        if now <= most:
            return view
        raise RuntimeError("too_long")
    keep = bisect.bisect_left(starts, True, key=lambda i: size(messages[i:], think) <= limit // 2)
    start = starts[min(keep, len(starts) - 1)]
    memo = {"turns": start, "text": summarize(messages[memo["turns"]:start], memo["text"], total, path)}
    view = recall(messages, memo)
    if size(view, think) > most:
        raise RuntimeError("too_long")
    say(dict(memo, kind="summary", turns=memo["turns"] + offset, load_id=load_id, think=think))
    return view


def chat(ask):
    path = talk(ask)
    try:
        open(path, "x").close()
    except FileExistsError:  # stopped before it began
        os.remove(path)
        return
    beat()
    think = bool(ask.get("think"))
    tokens, speed, first, full = 0, 0.0, None, False
    try:
        messages = ask["messages"] if read(STATE, {}).get("sees") else blind(ask["messages"])
        messages = [look(m) for m in fit(messages, ask.get("summary"), think, path, ask.get("offset", 0))]
        with contextlib.closing(listen(question(messages, think, cache_prompt=True, stream_options={"include_usage": True}), path)) as said:
            for v in said:
                for c in v.get("choices", []):
                    full = full or c.get("finish_reason") == "length"
                    d = c.get("delta", {})
                    for key, kind in (("reasoning_content", "thought"), ("content", "text")):
                        if d.get(key):
                            first = first or time.time()
                            say({"kind": kind, "text": d[key]})
                tokens = (v.get("usage") or {}).get("completion_tokens", tokens)
                speed = (v.get("timings") or {}).get("predicted_per_second", speed)
        beat()
        say({"kind": "done", "tokens": tokens, "per_second": speed or tokens / max(time.time() - (first or 0), 0.01),
             "full": full})
    except Stopped:
        pass
    finally:
        try:
            os.remove(path)
        except OSError:
            pass


def call(name, arg):
    try:
        {"guard": guard, "load": load, "status": status, "chat": chat, "photos": photos, "here": here, "hush": hush, "run": run,
         "halt": halt, "desk": lambda ask: say({"path": desk(ask)})}[name](json.loads(base64.b64decode(arg)))
    except KeyboardInterrupt:
        pass  # the user pressed stop
    except Exception as e:
        say({"error": "%s" % (e or type(e).__name__)})


# --- in the background ---------------------------------------------------------------

def detach(args):
    with open(os.path.join(ROOT, args[0] + ".log"), "ab") as log:
        return subprocess.Popen([sys.executable, os.path.abspath(__file__)] + args, stdin=subprocess.DEVNULL,
                                stdout=log, stderr=log, start_new_session=True)


def tail(path, size=400):
    try:
        with open(path, "rb") as f:
            f.seek(max(0, os.path.getsize(path) - size))
            # Jupyter asks its programs for colours: they would reach the user as noise.
            return re.sub(r"\x1b\[[0-9;]*m", "", f.read().decode("utf-8", "replace")).strip()
    except OSError:
        return ""


def healthy():
    try:
        with urllib.request.urlopen("http://127.0.0.1:%d/health" % PORT, timeout=5) as r:
            return r.status == 200
    except OSError:
        return False


def stop():
    for path, word in ((os.path.join(ROOT, "backup.pid"), "backup"), (WORKER, "engine.py"),
                       (os.path.join(ROOT, "server.pid"), "llama-server")):
        pid = read(path, 0)
        if alive(pid, word):
            os.killpg(pid, 15)  # each leads its own group: the program of a plugin goes with it
            for _ in range(50):
                if not alive(pid, word):
                    break
                time.sleep(0.2)
            else:
                os.killpg(pid, 9)


BLOCK = 8 << 20
PARALLEL_AT = 256 << 20


def ranges(url, start, total, *, block=None, window=3, pool=None):
    """Commit only an ordered prefix. Offline benchmarks can share a bounded pool."""
    # Large model files otherwise incur hundreds of redirects and TLS handshakes.
    block = block or BLOCK * (4 if total - start >= 1 << 30 else 1)
    def read_range(begin):
        end = min(begin + block, total) - 1
        req = urllib.request.Request(url, headers={"User-Agent": "fragua", "Range": f"bytes={begin}-{end}"})
        try:
            with urllib.request.urlopen(req, timeout=50) as r:
                if r.status != 206 or r.headers.get("Content-Range") != f"bytes {begin}-{end}/{total}":
                    raise OSError("unexpected range")
                data = r.read(end - begin + 1)
                if len(data) != end - begin + 1:
                    raise OSError("short range")
                return data
        except urllib.error.HTTPError as e:
            e.close()
            raise OSError("range unavailable") from e

    executor = ThreadPoolExecutor(max_workers=window) if pool is None else contextlib.nullcontext(pool)
    with executor as workers:
        todo = iter(range(start, total, block))
        pending = []
        for begin in todo:
            pending.append(workers.submit(read_range, begin))
            if len(pending) == window:
                yield pending.pop(0).result()
        for future in pending:
            yield future.result()


def signature(path, sha):
    st = os.stat(path)
    return [sha, st.st_size, st.st_ino, st.st_mtime_ns, st.st_ctime_ns]


def record_verified(path, sha):
    # Never trust a receipt outside the private machine cache. Metadata changes
    # invalidate it, so a healthy multi-GB model is not rehashed on every load.
    with contextlib.suppress(OSError):
        write(path + ".verified", signature(path, sha))


def verified(path, sha, local=False):
    try:
        if not sha or not os.path.isfile(path) or os.path.islink(path):
            return False
        stamp = signature(path, sha)
        if local and read(path + ".verified", None) == stamp:
            return True
        h = hashlib.sha256()
        with open(path, "rb") as f:
            for block in iter(lambda: f.read(4 << 20), b""):
                h.update(block)
        if h.hexdigest() != sha or signature(path, sha) != stamp:
            return False
        if local:
            record_verified(path, sha)
        return True
    except OSError:
        return False


def fetch(url, path, sha, stage=None, turn=0, of=1):
    """Downloads to `path`, going on from where it was, and checks it. It is the file `turn` of `of`."""
    if verified(path, sha, local=True):
        return "machine"
    part = path + ".part"
    os.makedirs(os.path.dirname(path), exist_ok=True)
    h = hashlib.sha256()
    resumed = os.path.exists(part)
    if resumed:
        with open(part, "rb") as f:
            for block in iter(lambda: f.read(1 << 22), b""):
                h.update(block)
        if sha and h.hexdigest() == sha:
            os.replace(part, path)
            record_verified(path, sha)
            return "partial"
    for attempt in range(5):
        have = os.path.getsize(part) if os.path.exists(part) else 0
        try:
            req = urllib.request.Request(url, headers={"User-Agent": "fragua", "Range": "bytes=%d-" % have})
            with urllib.request.urlopen(req, timeout=30) as r:
                if r.status != 206:
                    have = 0
                    h = hashlib.sha256()
                elif have and not r.headers.get("Content-Range", "").startswith(f"bytes {have}-"):
                    raise OSError("wrong offset")
                total, last = have + int(r.headers.get("Content-Length") or 0), 0
                # A CDN that rejects bounded ranges gets the normal resumable stream on retry.
                parallel = (attempt == 0 and url.startswith("https://huggingface.co/") and
                            total - have >= PARALLEL_AT and r.status == 206 and
                            r.headers.get("Content-Range") == f"bytes {have}-{total-1}/{total}")
                if parallel:
                    r.close()
                chunks = ranges(url, have, total) if parallel else iter(lambda: r.read1(1 << 20), b"")
                with open(part, "ab" if have else "wb") as f:
                    for block in chunks:
                        f.write(block)
                        h.update(block)
                        have += len(block)
                        if stage and total and time.time() - last > 1:
                            last = time.time()
                            write(STATE, dict(stage, progress=(turn + have / total) / of))
                            beat()
            if total and have < total:
                raise OSError("cut")
            if resumed and sha and h.hexdigest() != sha and attempt < 4:
                # A stale partial file can have valid length and corrupt bytes.
                # Restart once within the same retry budget.
                os.remove(part)
                h, resumed = hashlib.sha256(), False
                continue
            break
        except urllib.error.HTTPError as e:
            e.close()
            if e.code == 416 and have and attempt < 4:
                if sha and h.hexdigest() == sha:
                    break
                os.remove(part)
                h, resumed = hashlib.sha256(), False
                continue
            if attempt == 4 or (e.code != 429 and e.code < 500):
                raise RuntimeError("download answered HTTP %d" % e.code)
            # The site is busy. The machines of Colab share addresses, so others can use up our turn.
            ask = e.headers.get("Retry-After") or ""
            time.sleep(min(60, int(ask) if ask.isdigit() else 10 * (attempt + 1)))
        except (OSError, http.client.IncompleteRead):
            if attempt == 4:
                raise RuntimeError("the download was cut 5 times")
            time.sleep(2 * attempt + 1)
    if sha and h.hexdigest() != sha:
        os.remove(part)
        raise RuntimeError("the file does not match its checksum")
    os.replace(part, path)
    if sha:
        record_verified(path, sha)
    return "network"


def local_cuda(target):
    """Snapshot only byte-identical libraries. Never load from a new system search path."""
    for folder in CUDA_DIRS:
        try:
            paths = {name: os.path.realpath(os.path.join(folder, name)) for name in CUDA_LIBS}
            if not all(os.path.getsize(paths[name]) == size for name, (size, _) in CUDA_LIBS.items()):
                continue
            new = tempfile.mkdtemp(dir=ROOT)
            try:
                if all(verified_copy(paths[name], os.path.join(new, name), sha) for name, (_, sha) in CUDA_LIBS.items()):
                    os.replace(new, target)
                    return True
            finally:
                shutil.rmtree(new, ignore_errors=True)
        except OSError:
            continue
    return False


def receive_preview(path, sha):
    """Opt-in developer build before publication. Never run a partial or unpinned upload."""
    folder = read(os.path.join(ROOT, "cuda.json"), {})["folder"]
    deadline = time.monotonic() + 90
    while time.monotonic() < deadline:
        meta = read(os.path.join(folder, "preview.json"), {})
        if meta.get("sha256") == sha:
            break
        time.sleep(0.25)
    else:
        raise RuntimeError("preview unavailable")
    count = meta.get("chunks", 0)
    if not 1 <= count <= 16:
        raise RuntimeError("preview unavailable")
    with tempfile.TemporaryDirectory(dir=ROOT) as tmp:
        archive = os.path.join(tmp, "archive")
        with open(archive, "xb") as out:
            for i in range(count):
                with open(os.path.join(folder, f"preview{i}"), "rb") as chunk:
                    out.write(chunk.read(8 << 20))
        if not verified(archive, sha):
            raise RuntimeError("preview checksum mismatch")
        os.replace(archive, path)


def unpack(component, home, repo, release, name, sha, stats):
    """Only a complete, pinned archive can enter a fresh installation."""
    if os.path.isdir(home):
        stats[component] = {"source": "machine"}
        return
    if not re.fullmatch(r"[0-9a-f]{64}", sha):
        raise ValueError("invalid engine checksum")
    path = os.path.join(ROOT, name)
    start = time.monotonic()
    if release == "local":
        receive_preview(path, sha)
    else:
        fetch(f"https://github.com/{repo}/releases/download/{release}/{name}", path, sha)
    received = time.monotonic()
    entry = dict(source="preview" if release == "local" else "archive",
                 archive_bytes=os.path.getsize(path), fetch_seconds=round(received - start, 3))
    stats[component] = entry
    new = tempfile.mkdtemp(dir=ROOT)
    try:
        with tarfile.open(path) as t:
            t.extractall(new, filter="data")
        if component == "engine" and not any("llama-server" in files for _, _, files in os.walk(new)):
            raise RuntimeError("llama-server is missing")
        os.replace(new, home)
    finally:
        shutil.rmtree(new, ignore_errors=True)
        with contextlib.suppress(OSError):
            os.remove(path)
    entry["extract_seconds"] = round(time.monotonic() - received, 3)


def runtime(stats):
    name, sha = BUILDS["gpu"][1]
    folder = os.path.join(ROOT, "cudart-" + sha)
    start = time.monotonic()
    if sha == CUDA_LIBS_ARCHIVE and not os.path.isdir(folder) and local_cuda(folder):
        stats["runtime"] = dict(source="system", verify_seconds=round(time.monotonic() - start, 3))
        return [folder]
    unpack("runtime", folder, "ggml-org/llama.cpp", TAG, name % TAG, sha, stats)
    return [d for d, _, files in os.walk(folder) if "libcudart.so.12" in files]


def install(kind, stats):
    if kind in NATIVE:
        release, name, sha = NATIVE[kind]
        repo = "Epimete0/luntria"
        home = os.path.join(ROOT, "native-" + sha)
    else:
        release, repo = TAG, "ggml-org/llama.cpp"
        name, sha = BUILDS[kind][0]
        name = name % TAG
        home = os.path.join(ROOT, "llama-%s-%s" % (TAG, kind))
    stats["build"] = name
    with ThreadPoolExecutor(max_workers=1) as pool:
        cuda = pool.submit(runtime, stats) if kind != "cpu" else None
        unpack("engine", home, repo, release, name, sha, stats)
        extra = cuda.result() if cuda else []
    found = [d for d, _, files in os.walk(home) if "llama-server" in files]
    if not found:
        raise RuntimeError("llama-server is missing")
    libs = sorted({d for d, _, files in os.walk(home) if any(".so" in f for f in files)})
    return found[0], extra + libs


def make_room(folder, need):
    """If the disk is short, forgets the models and plugins that are not this one. If it is still short, says so."""
    have = sum(os.path.getsize(os.path.join(d, f)) for d, _, files in os.walk(folder) for f in files)
    if shutil.disk_usage(ROOT).free + have < need:
        for kind in ("models", "plugins"):
            for other in glob.glob(os.path.join(ROOT, kind, "*")):
                if other != folder:
                    shutil.rmtree(other, ignore_errors=True)
    if shutil.disk_usage(ROOT).free + have < need:
        raise RuntimeError("it does not fit in the disk of the machine")


DRIVE = "/content/drive/MyDrive"


def drive_files(model):
    """Use a pre-mounted Drive only after explicit opt-in. Never mount or request credentials."""
    if not model.get("drive") or not os.path.isdir(DRIVE):
        return []
    hashes = [p.get("sha256", "") for p in pieces(model)]
    if not all(re.fullmatch("[a-f0-9]{64}", h) for h in hashes):
        return []
    return [os.path.join(DRIVE, "Fragua", "modelos", h + ".gguf") for h in hashes]


def verified_copy(src, dst, sha):
    """A bad or interrupted copy never becomes a model. Never overwrite an existing Drive file."""
    tmp = dst + ".%d.part" % os.getpid()
    try:
        if os.path.lexists(dst) or not os.path.isfile(src):
            return False
        os.makedirs(os.path.dirname(dst), exist_ok=True)
        h = hashlib.sha256()
        with open(src, "rb") as source, open(tmp, "xb") as target:
            for block in iter(lambda: source.read(4 << 20), b""):
                h.update(block)
                target.write(block)
        if h.hexdigest() != sha or os.path.lexists(dst):
            return False
        os.replace(tmp, dst)
        return True
    except OSError:
        return False
    finally:
        with contextlib.suppress(OSError):
            os.remove(tmp)


def model_paths(model):
    # '%' cannot appear in a validated model path. Encoding only '/' keeps split
    # GGUF numbering intact and distinguishes Q4/x.gguf from Q4_x.gguf.
    folder = os.path.join(ROOT, "models", model["revision"])
    return [os.path.join(folder, p["file"].replace("/", "%2F")) for p in pieces(model)]


def backup(token):
    """Save an already selected model without touching the running server or its state."""
    result = os.path.join(ROOT, "backup.json")
    model = read(os.path.join(ROOT, "model.json"), {})
    if model.get("load_id") != token:
        return
    while True:
        s = read(STATE, {})
        if s.get("load_id") != token or s.get("stage") == "failed":
            return
        if s.get("stage") == "ready":
            break
        if not alive(read(WORKER, 0), "work"):
            return
        time.sleep(1)
    drive = drive_files(dict(model, drive=True))
    state = "unavailable"
    if drive:
        write(result, {"load_id": token, "drive": "saving"})
        state = "saved" if all(verified(dst, p["sha256"]) or verified_copy(src, dst, p["sha256"])
                               for src, dst, p in zip(model_paths(model), drive, pieces(model))) else "failed"
    write(result, {"load_id": token, "drive": state})


def hardware(model):
    expected = read(GUARD, {}).get("accelerator")
    if expected == "NONE":
        if model.get("memory", 0) > 0:
            raise RuntimeError("the selected model requires a GPU")
        return "cpu"
    detected = gpu()
    if not detected and (expected or model.get("memory", 0) > 0):
        # A transient nvidia-smi error must not silently select a CPU on a paid GPU.
        detected = gpu()
        if not detected:
            raise RuntimeError("the requested GPU is not available")
    if expected in ("T4", "L4", "A100", "H100") and expected not in detected.get("gpu", "").upper():
        raise RuntimeError("the machine does not have the requested GPU")
    return "gpu" if detected else "cpu"


def gpu_active(paths):
    """Whether the weights are on the card. Without this, a model on the CPU would look like a slow one.

    By the memory in use: at its usual detail the server does not write how many layers it moved, and
    Colab may not show which processes use the card. If it cannot be measured, a model that already
    answered is not thrown away after minutes of loading.
    """
    for _ in range(3):
        used = gpu().get("gpu_used_mb")
        if used is not None:
            return used * (1 << 20) >= sum(map(os.path.getsize, paths)) / 2
        time.sleep(1)
    return True


def prepare_weights(model, base, parts):
    write(STATE, dict(base, stage="downloading", progress=0))
    files, paths = pieces(model), model_paths(model)
    folder = os.path.dirname(paths[0])
    if not all(map(os.path.exists, paths)):
        make_room(folder, model.get("gigabytes", 0) * 1e9)
    drive = drive_files(model)
    to_save = []
    if model.get("drive"):
        base["drive"] = "reading" if drive else "unavailable"
        write(STATE, dict(base, stage="downloading", progress=0))
    restored, invalid = 0, False
    for i, (p, path) in enumerate(zip(files, paths)):
        part_start = time.monotonic()
        if drive and not os.path.exists(path) and os.path.exists(drive[i]):
            if verified_copy(drive[i], path, p["sha256"]):
                record_verified(path, p["sha256"])
                restored += 1
                parts.append(dict(source="drive", seconds=round(time.monotonic() - part_start, 3)))
                continue
            invalid = True
        if drive:
            base["drive"] = "failed" if invalid else None
            write(STATE, dict(base, stage="downloading", progress=i / len(files)))
        source = fetch("https://huggingface.co/%s/resolve/%s/%s" % (model["repo"], model["revision"], p["file"]), path,
                       p["sha256"], dict(base, stage="downloading"), i, len(files))
        parts.append(dict(source=source or "unknown", seconds=round(time.monotonic() - part_start, 3)))
        if drive and not os.path.exists(drive[i]):
            to_save.append((path, drive[i], p["sha256"]))
    if drive:
        base["drive"] = "restored" if restored == len(files) else "saving" if to_save else "saved"
        if invalid:
            base["drive"] = "failed"
    return paths, to_save, invalid


def stop_server(server_process):
    if server_process is not None and server_process.poll() is None:
        with contextlib.suppress(OSError):
            server_process.terminate()
            try:
                server_process.wait(timeout=3)
            except subprocess.TimeoutExpired:
                server_process.kill()
                server_process.wait()


def launch(model, base, paths, kind, installed, slot, native, deadline):
    """A native failure must release the port and GPU before retrying with the original projector."""
    home, libs = installed
    server_process = None
    downloaded = time.monotonic()
    try:
        write(STATE, dict(base, stage="loading"))
        env = dict(os.environ, LD_LIBRARY_PATH=":".join(libs + [NVIDIA_LIB, os.environ.get("LD_LIBRARY_PATH", "")]))
        if slot:
            try:
                base["cuda_source"] = restore_cuda(slot["folder"])
                compiled = os.path.join(slot["folder"], "compiled")
                os.makedirs(compiled, exist_ok=True)
                env.update(CUDA_CACHE_PATH=compiled, CUDA_CACHE_MAXSIZE=str(CUDA_SIZE_LIMIT))
            except OSError:
                slot = None
        # We already warm up with an actual chat below. Skip the separate synthetic run.
        cmd = [os.path.join(home, "llama-server"), "-m", paths[0], "-c", str(int(model["context"])), "-np", "1", "--jinja", "--no-warmup",
               "--host", "127.0.0.1", "--port", str(PORT)] + (["-ngl", "999"] if kind == "gpu" else [])
        if kind == "cpu" and model.get("id") == "prueba":
            # The small test model is memory-bound. Avoid busy-waiting on extra virtual cores.
            available = len(os.sched_getaffinity(0)) if hasattr(os, "sched_getaffinity") else os.cpu_count() or 1
            cmd += ["-t", str(min(4, available)), "-tb", str(min(4, available)), "--poll", "0"]
        weights, eyes = (paths[:-1], paths[-1:]) if model.get("eyes") else (paths, [])
        while True:
            with open(LOG, "wb") as log:
                p = server_process = subprocess.Popen(cmd + (["--image-max-tokens", str(PHOTO_TOKENS), "--mmproj"] + eyes if eyes else []), env=env,
                                                      stdin=subprocess.DEVNULL, stdout=log, stderr=log, start_new_session=True)
            write(os.path.join(ROOT, "server.pid"), p.pid)
            while p.poll() is None and not healthy():
                if time.monotonic() > deadline:
                    raise RuntimeError("the model took more than 15 minutes to load")
                beat()
                age = time.monotonic() - downloaded
                time.sleep(0.05 if age < 4 else 0.2 if age < 15 else 1)
            if p.poll() is None:
                if not eyes:
                    break
                # The program asks for the memory of a photo when the first one comes. Better to know it now.
                probe = time.monotonic()
                try:
                    warm(p, kind == "gpu", photo=True)
                    break
                except RuntimeError:
                    if native:
                        raise
                finally:
                    base["vision_seconds"] = round(time.monotonic() - probe, 2)
                p.kill()
                p.wait()
            elif native or not eyes:
                raise RuntimeError("the model did not load: " + tail(LOG))
            eyes = []  # a model that only reads is worth more than none
        base["sees"] = bool(eyes)
        loaded = time.monotonic()
        base["load_seconds"] = round(loaded - downloaded, 2)
        write(STATE, dict(base, stage="warming"))
        warm(p, kind == "gpu")
        if kind == "gpu" and not gpu_active(weights):
            raise RuntimeError("could not confirm that the model is using the GPU")
        beat()
        base.update(stage="ready", warm_seconds=round(time.monotonic() - loaded, 2), cuda_pending=bool(slot))
        return server_process, slot
    except BaseException:
        stop_server(server_process)
        raise


def work():
    model = read(os.path.join(ROOT, "model.json"), None)
    base = {"model": model["id"], "load_id": model.get("load_id")}
    started = time.monotonic()
    server_process = None
    try:
        kind = hardware(model)
        slot = read(os.path.join(ROOT, "cuda.json"), None) if kind == "gpu" else None
        cap = (slot or {}).get("native")
        if cap and cap not in NATIVE:
            cap, slot = None, slot.get("standard")
        attempts, parts = [], []

        def installer(target):
            stats = {}
            attempts.append(stats)
            begin = time.monotonic()
            try:
                return install(target, stats)
            finally:
                stats["seconds"] = round(time.monotonic() - begin, 3)

        # Only the installer runs concurrently. Never retry a corrupt or failed model as an engine failure.
        with ThreadPoolExecutor(max_workers=1) as pool:
            task = pool.submit(installer, cap or kind)
            weights_start = time.monotonic()
            paths, to_save, invalid = prepare_weights(model, base, parts)
            startup = dict(parts=parts, weights_seconds=round(time.monotonic() - weights_start, 3))
            try:
                installed = task.result()
            except Exception:
                if not cap:
                    raise
                startup["fallback"] = "install"
                cap, slot = None, slot["standard"]
                installed = installer(kind)
        base["download_seconds"] = round(time.monotonic() - started, 2)
        base["startup"] = dict(startup, attempts=attempts)
        deadline = time.monotonic() + 900
        try:
            server_process, slot = launch(model, base, paths, kind, installed, slot, cap, deadline)
        except (OSError, RuntimeError):
            if not cap or time.monotonic() >= deadline:
                raise
            base["startup"]["fallback"] = "launch"
            for key in ("cuda_source", "sees", "vision_seconds", "load_seconds"):
                base.pop(key, None)
            write(STATE, dict(base, stage="installing"))
            installed = installer(kind)
            server_process, slot = launch(model, base, paths, kind, installed, slot["standard"], None, deadline)
        base["startup"]["ready_seconds"] = round(time.monotonic() - started, 3)
        write(STATE, base)
        if slot:
            digest = pack_cuda(slot["folder"])
            base["cuda_pending"] = False
            if digest:
                base["cuda"] = dict(key=slot["key"], folder=slot["folder"], sha256=digest)
            with contextlib.suppress(OSError):
                write(STATE, base)
        if to_save:
            base["drive"] = "saved" if all(verified_copy(*item) for item in to_save) and not invalid else "failed"
            with contextlib.suppress(OSError):
                write(STATE, base)
    except Exception as e:
        stop_server(server_process)
        write(STATE, dict(base, stage="failed", detail=str(e)[:500]))


def packages(home, wanted):
    """The Python packages of a plugin, in its own folder: the ones of Colab stay as they are."""
    lib = os.path.join(home, "lib")
    if wanted and not os.path.exists(lib):
        os.makedirs(home, exist_ok=True)
        shutil.rmtree(lib + ".new", ignore_errors=True)
        with open(os.path.join(home, "requirements.txt"), "w") as f:
            for p in wanted:
                f.write(" ".join([p["name"]] + ["--hash=sha256:" + h for h in p["sha256"]]) + "\n")
        r = subprocess.run([sys.executable, "-m", "pip", "install", "-q", "--no-deps", "--only-binary", ":all:", "--require-hashes",
                            "--target", lib + ".new", "-r", f.name], capture_output=True, text=True, timeout=900)
        if r.returncode:
            raise RuntimeError("pip: " + r.stderr.strip()[-400:])
        os.replace(lib + ".new", lib)
    return lib


def job(name):
    folder = os.path.join(ROOT, "jobs", name)
    ask = read(os.path.join(folder, "job.json"), None)
    plugin = ask["plugin"]
    base = {"plugin": plugin["id"], "job": name}
    try:
        home = os.path.join(ROOT, "plugins", "%s-%s" % (plugin["id"], plugin["version"]))
        lib = packages(home, plugin.get("packages"))
        files = plugin.get("files") or []
        total, done = sum(f["bytes"] for f in files), 0
        if not all(os.path.exists(os.path.join(home, f["path"])) for f in files):
            make_room(home, total)
        for f in files:
            if ".." in f["path"]:
                raise ValueError("bad path")
            fetch(f["url"], os.path.join(home, f["path"]), f["sha256"], dict(base, stage="downloading"),
                  done / f["bytes"], total / f["bytes"])
            done += f["bytes"]
        result = perform(folder, plugin, base, dict(PYTHONPATH=lib, FRAGUA_PLUGIN=home))
        beat()
        write(STATE, dict(base, stage="done", result=result))
    except Exception as e:
        write(STATE, dict(base, stage="failed", detail=str(e)[:500]))


def perform(folder, plugin, base, extra):
    """Runs the program of the plugin and follows its steps, until it leaves its result in `out`."""
    write(STATE, dict(base, stage="working"))
    log = os.path.join(folder, "program.log")
    env = {k: v for k, v in os.environ.items() if not k.startswith("TBE_")}
    problem = None
    with open(log, "wb") as err:
        p = subprocess.Popen([sys.executable, "-u", "program.py"], cwd=folder, env=dict(env, **extra),
                             stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=err)

        def pulse():
            # Working counts as use, but not for ever: a program that hangs must not keep the machine on.
            end = time.time() + plugin["minutes"] * 60
            while p.poll() is None:
                if time.time() > end:
                    p.kill()
                    break
                beat()
                time.sleep(5)
        t = threading.Thread(target=pulse, daemon=True)
        t.start()
        with p:
            for raw in p.stdout:
                if not raw.startswith(b"@@step "):
                    err.write(raw)
                    continue
                v = json.loads(raw[7:])
                problem = v.get("error") or problem
                write(STATE, dict(base, stage="working", step=v.get("step"), progress=v.get("progress")))
    if problem or p.returncode:
        raise RuntimeError(problem or tail(log) or "the program ended with %s" % p.returncode)
    path = os.path.join(folder, "out", plugin["result"])
    with open(path, "rb") as f:
        body = f.read()
    return {"path": path, "bytes": len(body), "sha256": hashlib.sha256(body).hexdigest(),
            "report": read(os.path.join(folder, "out", "report.json"), {})}


def blank(side):
    """A plain photo."""
    def part(kind, body):
        return struct.pack(">I", len(body)) + kind + body + struct.pack(">I", zlib.crc32(kind + body))
    rows = (b"\0" + b"\x80" * (3 * side)) * side
    png = (b"\x89PNG\r\n\x1a\n" + part(b"IHDR", struct.pack(">IIBBBBB", side, side, 8, 2, 0, 0, 0)) +
           part(b"IDAT", zlib.compress(rows)) + part(b"IEND", b""))
    return {"type": "image_url", "image_url": {"url": "data:image/png;base64," + base64.b64encode(png).decode()}}


def warm(server, gpu=True, photo=False):
    """One short answer before saying "ready".

    First use may trigger driver JIT for some kernels. Exercise the actual chat path
    before reporting readiness, even with a native build or a restored CUDA cache.
    """
    box = {}

    def ask():
        # Keep the usual batch for the GPU. Tiny models may have only 128 tokens,
        # including the template, so give those a single short prompt instead.
        # A photo as big as they come, to know that its memory is there. A processor has plenty, and would take minutes.
        for prompt in ([blank(1024 if gpu else 224), {"type": "text", "text": "Hola"}],) if photo else ("Hola. " * 40, "Hola") if gpu else ("Hola",):
            body = question([{"role": "user", "content": prompt}], False, max_tokens=4 if gpu else 1)
            try:
                with urllib.request.urlopen(urllib.request.Request(
                        "http://127.0.0.1:%d/v1/chat/completions" % PORT, json.dumps(body).encode(),
                        {"Content-Type": "application/json"}), timeout=900) as r:
                    r.read()
                return
            except urllib.error.HTTPError as e:
                with e:
                    detail = e.read(500).decode("utf-8", "replace")
                if prompt != "Hola" and e.code in (400, 413, 422) and re.search(r"context|n_ctx|too long", detail, re.I):
                    continue
                box["error"] = "%s: %s" % (e, detail)
                return
            except Exception as e:
                box["error"] = e
                return
    t = threading.Thread(target=ask, daemon=True)
    t.start()
    while t.is_alive():
        if server.poll() is not None:
            raise RuntimeError("the model stopped while warming up: " + tail(LOG))
        beat()
        t.join(1)
    if "error" in box:
        raise RuntimeError("the model loaded but does not answer: %s" % box["error"])


def left(g):
    """Seconds until the power-off."""
    if not all(type(g[key]) in (int, float) and math.isfinite(g[key]) and g[key] > 0
               for key in ("since", "idle_minutes", "max_minutes")) or g["max_minutes"] > 720 or g["since"] > time.time() + 1:
        raise ValueError("invalid power-off limits")
    idle = os.path.getmtime(BEAT) + g["idle_minutes"] * 60
    return min(idle, g["since"] + g["max_minutes"] * 60) - time.time()


def watch():
    while True:
        try:
            remaining = left(read(GUARD, {}))
            if remaining <= 0:
                break
        except Exception as e:
            # Without its limits or its beat it cannot know: better off than forgotten.
            print("the guard lost its limits:", repr(e), flush=True)
            break
        time.sleep(min(10, remaining))
    # What google.colab.runtime.unassign() does. Tried until the machine is gone.
    while True:
        try:
            urllib.request.urlopen(urllib.request.Request(
                "http://%s/unassign" % os.environ["TBE_RUNTIME_ADDR"], data=b"", method="POST"), timeout=30).close()
        except Exception as e:
            print("power-off failed:", e, flush=True)
        time.sleep(20)


if __name__ == "__main__":
    {"work": work, "guard": watch, "job": job, "backup": backup}[sys.argv[1]](*sys.argv[2:])
