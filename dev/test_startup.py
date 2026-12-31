"""Offline integration of engine fallback and the original lease, using fake-colab.mjs."""
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time
import unittest
from unittest import mock
import urllib.request

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "remote"))
import engine

HOST = "127.0.0.1:8790"
URL = "http://" + HOST
MACHINES = URL + "/v1beta/runtimes"


class Startup(unittest.TestCase):
    def test_failed_candidate_and_official_do_not_renew_the_guard(self):
        with subprocess.Popen(["node", str(ROOT / "dev/fake-colab.mjs")],
                              stdout=subprocess.PIPE, text=True) as fake, tempfile.TemporaryDirectory() as folder:
            try:
                # Do not send requests if another service already owns the port.
                self.assertEqual(fake.stdout.readline().strip(), "FRAGUA_DEV_SERVER=" + URL)
                with urllib.request.urlopen(MACHINES + "?runtimeId=fragua-test", b"{}", timeout=5):
                    pass
                root = Path(folder)
                limits = dict(since=time.time() - 301, max_minutes=5, idle_minutes=5, accelerator="T4")
                engine.write(root / "guard.json", limits)
                engine.write(root / "model.json", dict(id="m", file="m.gguf", repo="a/b", revision="abc",
                                                        sha256="a" * 64, context=8192))
                engine.write(root / "cuda.json", dict(native="7.5", standard={}))
                failed = mock.Mock(side_effect=RuntimeError("checksum mismatch"))
                with mock.patch.multiple(engine, ROOT=folder, GUARD=root / "guard.json", BEAT=root / "beat",
                                         STATE=root / "state.json", NATIVE={"7.5": ["local", "m.tar.gz", "a" * 64]},
                                         gpu=lambda: {"gpu": "Tesla T4"}, install=failed, fetch=lambda *_: None), \
                        mock.patch.dict(os.environ, TBE_RUNTIME_ADDR=HOST):
                    engine.beat()
                    engine.work()
                    self.assertEqual([call.args[0] for call in failed.call_args_list], ["7.5", "gpu"])
                    self.assertEqual(engine.read(engine.STATE, {})["stage"], "failed")
                    self.assertEqual(engine.read(engine.GUARD, {}), limits)
                    with urllib.request.urlopen(MACHINES, timeout=5) as r:
                        self.assertEqual(len(json.load(r)["runtimes"]), 1)
                    # End the loop after the first real POST to the simulator.
                    with mock.patch("time.sleep", side_effect=SystemExit), self.assertRaises(SystemExit):
                        engine.watch()
                    with urllib.request.urlopen(MACHINES, timeout=5) as r:
                        self.assertEqual(json.load(r)["runtimes"], [])
            finally:
                fake.terminate()


if __name__ == "__main__":
    unittest.main()
