"""Offline GGUF transport experiment. No GPU, model, tokens or external requests."""
import hashlib
import io
import json
import os
from pathlib import Path
from statistics import median
import sys
import tempfile
import threading
import time
from concurrent.futures import ThreadPoolExecutor
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "remote"))
import engine

MIB = 1 << 20
SCALE = 64
SIZES = (5966095584, 918166080)  # Only the lengths of the two files in the cold T4 comparison.
MODES = ("current", "overlap", "larger", "shared")
RANGES = engine.ranges


class Link:
    """Inject per-request delay and a per-stream or aggregate throughput ceiling."""

    def __init__(self, files, shared):
        self.files = files
        self.shared = shared
        self.lock = threading.Lock()
        self.slots = threading.BoundedSemaphore(6)
        self.calls = self.active = self.peak = 0
        self.available = 0

    def open(self, request, **_):
        with self.slots:
            return self.transfer(request)

    def transfer(self, request):
        data = self.files[request.full_url]
        first, last = request.headers["Range"][6:].split("-")
        start, end = int(first), int(last) + 1 if last else len(data)
        with self.lock:
            self.calls += 1
            self.active += 1
            self.peak = max(self.peak, self.active)
        try:
            time.sleep(0.002 if self.shared else 0.015)
            # fetch() closes the unbounded probe as soon as it gets the headers.
            if last:
                if self.shared:
                    with self.lock:
                        self.available = max(self.available, time.monotonic()) + (end - start) / (48 * MIB)
                        deadline = self.available
                    time.sleep(max(0, deadline - time.monotonic()))
                else:
                    time.sleep((end - start) / (32 * MIB))
            response = io.BytesIO(data[start:end] if last else b"")
            response.status = 206
            response.headers = {"Content-Length": str(end - start),
                                "Content-Range": f"bytes {start}-{end-1}/{len(data)}"}
            return response
        finally:
            with self.lock:
                self.active -= 1


def measure(root, files, checksums, shared, mode):
    link = Link(files, shared)
    # The synthetic files are smaller than the production thresholds. Scale both
    # block sizes and thresholds, keeping exactly the original number of ranges.
    def ranges(url, start, total):
        large = total - start >= (1 << 30) // SCALE
        block = (32 if large or mode in ("larger", "shared") else 8) * MIB // SCALE
        return RANGES(url, start, total, block=block, pool=pool, window=6 if mode == "shared" else 3)

    def get(index):
        path = str(root / str(index))
        source = engine.fetch(list(files)[index], path, checksums[index])
        if source != "network":
            raise RuntimeError("unexpected cache hit")

    start = time.monotonic()
    with ThreadPoolExecutor(max_workers=6) as pool, patch.object(engine, "ranges", ranges), \
            patch.object(engine, "PARALLEL_AT", engine.PARALLEL_AT // SCALE), \
            patch("urllib.request.urlopen", link.open):
        if mode == "current":
            for i in range(len(files)):
                get(i)
        else:
            with ThreadPoolExecutor(max_workers=2) as pair:
                list(pair.map(get, range(len(files))))
    elapsed = time.monotonic() - start
    if link.peak > 6 or link.calls != (208 if mode in ("larger", "shared") else 290):
        raise RuntimeError(f"unexpected request budget {link.peak} / {link.calls}")
    return elapsed, link.calls, link.peak


def cache(root, files, hashes):
    # Local directories stand in for the two mounts. No access to a real Drive.
    drive = root / "mock-drive"
    drive.mkdir()
    model = dict(file="sample.gguf", sha256=hashes[0], repo="example/model", revision="a" * 40,
                 eyes=dict(file="mmproj.gguf", sha256=hashes[1]), drive=True)
    with patch.multiple(engine, ROOT=str(root), STATE=str(root / "state"), DRIVE=str(drive)), \
            patch("urllib.request.urlopen", side_effect=AssertionError("unexpected network access")):
        for path, body in zip(engine.drive_files(model), files.values()):
            Path(path).parent.mkdir(parents=True, exist_ok=True)
            Path(path).write_bytes(body)
        for source in ("drive", "machine"):
            parts = []
            start = time.monotonic()
            engine.prepare_weights(model, {}, parts)
            if [item["source"] for item in parts] != [source, source]:
                raise RuntimeError("unexpected source")
            print(json.dumps(dict(source=source, seconds=round(time.monotonic() - start, 5))))


def main():
    files = {f"https://huggingface.co/example/model/resolve/test/{i}.gguf": os.urandom(n // SCALE)
             for i, n in enumerate(SIZES)}
    checksums = [hashlib.sha256(data).hexdigest() for data in files.values()]
    for shared in (False, True):
        times = {mode: [] for mode in MODES}
        for order in (MODES, MODES[::-1], MODES[2:] + MODES[:2]):
            for mode in order:
                with tempfile.TemporaryDirectory() as tmp:
                    seconds, calls, peak = measure(Path(tmp), files, checksums, shared, mode)
                times[mode].append(round(seconds, 3))
                print(json.dumps(dict(shared=shared, mode=mode, seconds=times[mode][-1],
                                      requests=calls, peak=peak)), flush=True)
        print(json.dumps(dict(shared=shared, medians={k: median(v) for k, v in times.items()})), flush=True)
    with tempfile.TemporaryDirectory() as tmp:
        cache(Path(tmp), files, checksums)


if __name__ == "__main__":
    main()
