"""A figure of speed counts only for correct steps. Here is what the benchmark's fingerprint sees."""

import importlib.util
from pathlib import Path

import numpy as np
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


def test_it_covers_every_column_that_the_binding_gives(speed):
    env, _ = speed.tables()
    assert set(env._tables.step(env._tables.random_actions())) == set(speed.COLUMNS)


def test_one_changed_value_type_or_shape_of_any_column_changes_it(speed):
    env, _ = speed.tables()
    step = speed.columns(env.step(env._tables.random_actions()))
    seen = {speed.digest(step)}
    for name in speed.COLUMNS:
        array = np.array(step[name])
        flipped = array.copy()
        flipped.reshape(-1).view(np.uint8)[-1] ^= 1
        for wrong in (flipped, array.view(f"V{array.itemsize}"), array.reshape(1, *array.shape)):
            seen.add(speed.digest(step | {name: wrong}))
    assert len(seen) == 1 + 3 * len(speed.COLUMNS)
