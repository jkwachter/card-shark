"""A whole run of pytest-benchmark takes seconds, so it waits for the close (python ci/check.py --close)."""

import json
import os
import platform
import subprocess
import sys
from pathlib import Path

import pytest

BENCHES = Path(__file__).resolve().parents[1] / "benches"
pytestmark = pytest.mark.skipif(os.name != "nt", reason="speed is measured on Windows only")


def test_a_stored_result_names_the_binding_but_not_the_user_or_the_computer(tmp_path):
    words = ["-I", "-B", "-m", "pytest", BENCHES / "test_nothing.py", f"--benchmark-json={tmp_path / 'result.json'}"]
    done = subprocess.run([sys.executable, *words], capture_output=True, text=True, cwd=BENCHES.parents[1])
    assert done.returncode == 0, done.stdout
    stored = (tmp_path / "result.json").read_text(encoding="utf-8")
    assert json.loads(stored)["machine_info"]["binding"]["profile"] == "release"
    for name in (platform.node(), Path.home().name):
        assert name.lower() not in stored.lower()
