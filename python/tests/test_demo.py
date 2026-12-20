"""The demonstration in examples/ runs, and plays the same games on every system and in every Python."""

import importlib.util
from pathlib import Path

import pytest

DEMO = Path(__file__).resolve().parents[2] / "examples/demo.py"


@pytest.fixture(scope="module")
def demo():
    spec = importlib.util.spec_from_file_location("demo", DEMO)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def test_the_demonstration_runs_in_small(demo, capsys):
    fingerprint = demo.main(hands=20, steps=20)
    shown = capsys.readouterr().out
    for line in ("kuhn, 3 players, game 0:", "  the open card is ", "  refused: action is 0 (fold), but seat 0",
                 "while 5,000 more rows were played: unchanged.", "5,000 hands of Leduc at 250 tables, seed 7:"):
        assert line in shown
    # Equal in the container and on Windows, with NumPy 1.26 and 2.5. A full run gives be011d261d6543af.
    assert fingerprint == "e0de4651f2dde060"
