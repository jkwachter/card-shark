"""In a Linux container with a memory limit, too much memory gives MemoryError, and Python lives on.

Not part of the check. Run it after the check, when the engine is built:

    python ci/container.py --memory 1g python ci/python_tests.py --all-pythons python/limits
"""

import warnings
from pathlib import Path

import numpy as np
import pytest

from cardshark._native import Tables

CGROUP = Path("/sys/fs/cgroup")
ROW = 807  # bytes of one row of Leduc in all columns


def number(name):
    text = (CGROUP / name).read_text() if (CGROUP / name).exists() else "max"
    return int(text) if text.strip().isdigit() else None


LIMIT = number("memory.max")
pytestmark = pytest.mark.skipif(LIMIT is None, reason="only in a container with a memory limit")


@pytest.fixture(autouse=True)
def no_warnings_as_errors():
    """Holding many steps warns on purpose here."""
    with warnings.catch_warnings():
        warnings.simplefilter("ignore")
        yield


def leduc(tables):
    return Tables("leduc", {}, tables, [7], "training", 0, 0)


def test_too_many_tables_are_refused_at_set_up():
    with pytest.raises(MemoryError, match="need at least"):
        leduc(LIMIT // ROW)


def test_held_steps_are_refused_and_the_rest_of_the_program_goes_on():
    """Each step takes a tenth of the limit. While the steps are held, the program may still take a
    sixteenth of it; after letting go, a quarter."""
    tables = leduc(LIMIT // 10 // ROW)
    held = []
    with pytest.raises(MemoryError, match="the next step needs"):
        while True:
            held.append(tables.step(tables.random_actions()))
    assert len(held) >= 4
    room = np.ones(LIMIT // 16, dtype=np.uint8)  # ones, so that every page is touched
    del room
    held.clear()
    tables.step(tables.random_actions())
    learner = np.ones(LIMIT // 4, dtype=np.uint8)  # ones, so that every page is touched
    assert learner.sum() == LIMIT // 4
    del learner
    tables.step(tables.random_actions())
