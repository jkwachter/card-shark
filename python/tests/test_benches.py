"""Benchmarks do not run in the check. Here is what must hold for their results."""

import importlib.util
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


def test_another_or_an_older_binding_is_refused(tmp_path):
    spec = importlib.util.spec_from_file_location("benches_conftest", BENCHES / "conftest.py")
    conftest = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(conftest)
    loaded, built, source = (tmp_path / name for name in ("_native.pyd", "_native.dll", "lib.rs"))
    for file in (loaded, built, source):
        file.write_bytes(b"one build")
    os.utime(source, (built.stat().st_mtime - 10,) * 2)
    built.with_suffix(".d").write_text(f"{built}: {str(source).replace(' ', chr(92) + ' ')}\n", encoding="utf-8")
    assert len(conftest.binding(loaded, built)["sha256"]) == 64
    os.utime(source, (built.stat().st_mtime + 10,) * 2)
    with pytest.raises(ValueError, match="older than"):
        conftest.binding(loaded, built)
    loaded.write_bytes(b"another")
    with pytest.raises(ValueError, match="is not the one"):
        conftest.binding(loaded, built)
