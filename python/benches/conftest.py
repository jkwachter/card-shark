"""Says in every result which binding was measured, and refuses any but the release build of this checkout as it is."""

import hashlib
import platform
import sys
from pathlib import Path

import pytest

import cardshark._native as native

CI = Path(__file__).resolve().parents[2] / "ci"
sys.path.insert(0, str(CI))
from measure import describe  # noqa: E402
from python_tests import TARGET, built_from  # noqa: E402

BINDING = pytest.StashKey[dict]()


def binding(loaded: Path, built: Path, source: str) -> dict:
    """What it is. It must be Cargo's release file, byte by byte, and made from `source`."""
    if not built.exists() or hashlib.sha256(loaded.read_bytes()).digest() != hashlib.sha256(built.read_bytes()).digest():
        raise ValueError(f"The installed binding is not the one in {built.parent}: it is older, or a debug build.")
    made_from = built.with_name("binding-built-from")
    if not made_from.exists() or made_from.read_text() != source:
        raise ValueError("The installed binding was not built from the present source, settings and compiler.")
    about = describe(built)
    return {key: about[key] for key in ("sha256", "commit", "changed files", "compiler", "profile")} | {"python": platform.python_version()}


def pytest_configure(config):
    try:
        config.stash[BINDING] = binding(Path(native.__file__), TARGET / "release/_native.dll", built_from())
    except ValueError as reason:
        pytest.exit(f"{reason} Run: python ci/python_tests.py", returncode=4)


def pytest_report_header(config):
    return [f"binding: {key} {value}" for key, value in config.stash[BINDING].items()]


def pytest_benchmark_update_machine_info(config, machine_info):
    """pytest-benchmark would store the name of the computer."""
    del machine_info["node"]
    machine_info["binding"] = config.stash[BINDING]
