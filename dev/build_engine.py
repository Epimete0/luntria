"""Build Linux llama-server in a pinned, offline CUDA container. Does not need a GPU."""
import argparse
import hashlib
from pathlib import Path
import shutil
import subprocess
import urllib.request

ROOT = Path(__file__).resolve().parents[1]
IMAGE = "nvidia/cuda:12.8.2-devel-ubuntu24.04@sha256:38ce689230907646c84d57c37653259f8a021ba8c1b1525fa2a0d9654cc895e0"
INPUTS = {
    "llama": ("https://codeload.github.com/ggml-org/llama.cpp/tar.gz/2342220a621866a309498e003a894d5083ec8909",
              "70301fb9078e54b2565a21fd50c316d8ae094636d59be977dd2db755557cacc8"),
    "cccl": ("https://codeload.github.com/NVIDIA/cccl/tar.gz/refs/tags/v3.4.3",
             "2b3eee7b044f528408b45ab85535ce6c7430b063d5bc939599a4e038da7cf6fb"),
    "cmake": ("https://github.com/Kitware/CMake/releases/download/v3.31.8/cmake-3.31.8-linux-x86_64.tar.gz",
              "630615d8e98ac33eba7fbe472626dff5c899c85af3c024585ae109166a6909d0"),
}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("target", choices=["75", "80", "89", "120a", "multi"], nargs="?", default="75")
    parser.add_argument("--jobs", type=int, default=3, choices=range(1, 9))
    args = parser.parse_args()
    sources = ROOT / "target/llama-input"
    output = ROOT / "target/engines" / args.target
    for folder in (sources, output):
        folder.mkdir(parents=True, exist_ok=True)
    for name, (url, digest) in INPUTS.items():
        path = sources / (name + ".tar.gz")
        if not path.exists():
            part = path.with_suffix(".part")
            with urllib.request.urlopen(url, timeout=180) as response, part.open("wb") as f:
                shutil.copyfileobj(response, f)
            part.replace(path)
        with path.open("rb") as f:
            if hashlib.file_digest(f, "sha256").hexdigest() != digest:
                raise ValueError(f"SHA-256 mismatch: {path}")
    # No repository, credentials, Docker socket or GPU in the build environment.
    subprocess.run(["docker", "run", "--rm", "--network=none", "--platform=linux/amd64",
                    "-v", f"{sources}:/inputs:ro", "-v", f"{output}:/out",
                    "-v", f"{ROOT / 'dev/build_engine.sh'}:/build.sh:ro",
                    IMAGE, "bash", "/build.sh", args.target, str(args.jobs)], check=True)


if __name__ == "__main__":
    main()
