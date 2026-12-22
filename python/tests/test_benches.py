"""Benchmarks do not run in the check. Here is what must hold for their results; python/close stores one."""

import importlib.util
import os
from pathlib import Path

import pytest

BENCHES = Path(__file__).resolve().parents[1] / "benches"
pytestmark = pytest.mark.skipif(os.name != "nt", reason="speed is measured on Windows only")


@pytest.fixture
def conftest():
    spec = importlib.util.spec_from_file_location("benches_conftest", BENCHES / "conftest.py")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def test_another_or_an_older_binding_is_refused(tmp_path, conftest):
    loaded, built, made_from = (tmp_path / name for name in ("_native.pyd", "_native.dll", "binding-built-from"))
    for file in (loaded, built, made_from):
        file.write_bytes(b"one build")
    assert len(conftest.binding(loaded, built, "one build")["sha256"]) == 64
    with pytest.raises(ValueError, match="not built from the present source"):
        conftest.binding(loaded, built, "another")
    loaded.write_bytes(b"another")
    with pytest.raises(ValueError, match="is not the one"):
        conftest.binding(loaded, built, "one build")


@pytest.mark.parametrize("name", ["Cargo.toml", "Cargo.lock", "crates/one/Cargo.toml", "crates/one/src/deep/new.rs", "python/cardshark/deep/new.py"])
def test_every_source_and_setting_counts(tmp_path, conftest, name):
    before = conftest.built_from(tmp_path)
    (tmp_path / name).parent.mkdir(parents=True, exist_ok=True)
    (tmp_path / name).write_text("one")
    one = conftest.built_from(tmp_path)
    (tmp_path / name).write_text("two")
    assert len({before, one, conftest.built_from(tmp_path)}) == 3
