"""A figure of speed counts only for correct steps. Here is what the benchmark's fingerprint sees;
python/close replays the steps it was pinned on."""

import importlib.util
from pathlib import Path

import numpy as np
import pytest

import cardshark  # noqa: F401  imported while collecting, so that no test pays for it

SPEED = Path(__file__).resolve().parents[1] / "benches" / "test_leduc.py"
# Of the first step and the 100 after it, for each way of choosing: the start of what the close replays,
# about 0.2 s. Any value, type or shape of any column changes it.
FIRST_STEPS, FIRST_FINGERPRINTS = 100, {
    "numpy": "c7c4a7c6e270becaf88810e8f4cf60fb74d06d3d1f53c0874d71fc5c40c4fe90",
    "engine": "0adaafd0de6ed6bfc2bde089cf08b4b77ffb7fc7414841433af8a2a3446426c2"}


@pytest.fixture(scope="module")
def speed():
    spec = importlib.util.spec_from_file_location("benches_leduc", SPEED)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def test_python_shows_the_first_steps_that_the_fingerprint_was_pinned_on(speed):
    found = {choice: speed.record(choice, FIRST_STEPS)[2] for choice in FIRST_FINGERPRINTS}
    assert found == FIRST_FINGERPRINTS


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
