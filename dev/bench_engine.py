"""Time verified installation on Linux from local archives. No network, driver or model."""
import argparse
import json
import os
from pathlib import Path
import sys
import tempfile
import time

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "remote"))
import engine


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("official", type=Path)
    parser.add_argument("runtime", type=Path)
    parser.add_argument("--native", type=Path)
    parser.add_argument("--sha256")
    args = parser.parse_args()
    if bool(args.native) != bool(args.sha256):
        parser.error("pass both --native and --sha256")
    files = dict(zip((sha for _, sha in engine.BUILDS["gpu"]), [args.official, args.runtime]))
    engine.NATIVE = {}
    if args.native:
        engine.NATIVE["7.5"] = ["bench", args.native.name, args.sha256]
        files[args.sha256] = args.native

    def offline(_, path, sha):
        # No downloads. Copy and hash in one pass, simulating delivery from a local mirror.
        if not engine.verified_copy(str(files[sha]), path, sha):
            raise RuntimeError("copy or checksum failed")

    def measure(root, kind, dirs=()):
        root.mkdir()
        engine.ROOT, engine.CUDA_DIRS = str(root), dirs
        start = time.monotonic()
        stats = {}
        home, libs = engine.install(kind, stats)
        stats["wall_seconds"] = round(time.monotonic() - start, 3)
        if not os.access(Path(home) / "llama-server", os.X_OK):
            raise RuntimeError("not executable")
        print(json.dumps(stats), flush=True)
        return next(folder for folder in libs if (Path(folder) / "libcudart.so.12").is_file())

    engine.fetch = offline
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        libs = measure(root / "upstream", "gpu")
        measure(root / "system", "gpu", (libs,))
        if args.native:
            measure(root / "candidate", "7.5", (libs,))


if __name__ == "__main__":
    main()
