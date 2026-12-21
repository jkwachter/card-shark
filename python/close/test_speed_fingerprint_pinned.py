"""The steps that the speed benchmark's fingerprint was pinned on, replayed. It takes about
2 s, over the limit of the check, so it waits for the close (python ci/check.py --close)."""

import importlib.util
from pathlib import Path

import pytest

SPEED = Path(__file__).resolve().parents[1] / "benches" / "test_leduc.py"


@pytest.fixture(scope="module")
def speed():
    spec = importlib.util.spec_from_file_location("benches_leduc", SPEED)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def test_python_shows_the_steps_that_the_fingerprint_was_pinned_on(speed):
    assert {choice: speed.record(choice)[2] for choice in speed.FINGERPRINTS} == speed.FINGERPRINTS
