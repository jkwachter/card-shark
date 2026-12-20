"""Says in every result which binding was measured, and refuses any but the release build of this checkout as it is."""

import hashlib
import platform
import re
import sys
from pathlib import Path

import pytest

import cardshark._native as native

CI = Path(__file__).resolve().parents[2] / "ci"
sys.path.insert(0, str(CI))
from measure import describe  # noqa: E402
from python_tests import TARGET  # noqa: E402

BINDING = pytest.StashKey[dict]()


def binding(loaded: Path, built: Path) -> dict:
    if not built.exists() or hashlib.sha256(loaded.read_bytes()).digest() != hashlib.sha256(built.read_bytes()).digest():
        raise ValueError(f"The installed binding is not the one in {built.parent}: it is older, or a debug build.")
    # Cargo lists what the binding was built from, and a space in a name as "\ ".
    sources = re.split(r"(?<!\\) ", built.with_suffix(".d").read_text(encoding="utf-8").split(": ", 1)[1].strip())
    newer = [name for name in sources if Path(name.replace("\\ ", " ")).stat().st_mtime > built.stat().st_mtime]
    if newer:
        raise ValueError(f"The installed binding is older than {newer[0]}.")
    about = describe([str(built)])
    return {key: about[key] for key in ("sha256", "commit", "changed files", "compiler", "profile")} | {"python": platform.python_version()}


def pytest_configure(config):
    try:
        config.stash[BINDING] = binding(Path(native.__file__), TARGET / "release/_native.dll")
    except ValueError as reason:
        pytest.exit(f"{reason} Run: python ci/python_tests.py", returncode=4)


def pytest_report_header(config):
    return [f"binding: {key} {value}" for key, value in config.stash[BINDING].items()]


def pytest_benchmark_update_machine_info(config, machine_info):
    """pytest-benchmark would store the name of the computer."""
    del machine_info["node"]
    machine_info["binding"] = config.stash[BINDING]
