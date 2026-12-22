"""The solving demonstration in examples/ prints the figures that the charter promises."""

import importlib.util
import re
from pathlib import Path

import pytest

SCRIPT = Path(__file__).resolve().parents[2] / "examples/solve.py"


@pytest.fixture(scope="module")
def demo():
    spec = importlib.util.spec_from_file_location("solve_demo", SCRIPT)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def figure(shown, before):
    """The number printed right after `before`."""
    return float(re.search(re.escape(before) + r" (-?\d+\.\d+)", shown).group(1))


def test_the_demonstration_prints_the_promised_figures(demo, capsys):
    demo.main()
    shown = capsys.readouterr().out
    assert "OpenSpiel's figures: open_spiel 2.0.2, from crates/cardshark-algos/tests/data/openspiel-2.0.2.json, " \
           "sha256 e5ef45d7d745cef95d42e7af27f68c88c0908c1e3af97ec61e28df4997f2dbde" in shown
    for algorithm, within in (("cfr+", 1e-6), ("dcfr", 1e-6), ("pcfr+", 1e-12)):
        assert abs(figure(shown, f"  {algorithm:<8}") + 1 / 18) <= within  # M-8a; PCFR+ to the last digits
    assert abs(figure(shown, "kuhn: seat 0 gains 0.375000, seat 1 gains 0.541667; exploitability, their mean:")
               - 11 / 24) <= 1e-12
    assert "OpenSpiel: 0.458333333333" in shown and "OpenSpiel: 2.37361111111" in shown
    assert abs(figure(shown, "the published equilibrium: NashConv")) <= 1e-12
    assert figure(shown, "iterations: exploitability") <= 1e-3
    assert "(published: -7/240, -1/48, 1/20)" in shown and "not a measurement)" in shown


def test_a_missing_file_is_said_plainly_and_the_rest_still_runs(demo, capsys, monkeypatch):
    monkeypatch.setattr(demo, "OPENSPIEL", demo.TOP / "crates/cardshark-algos/tests/data/gone.json")
    demo.main(iterations=100, target=0.5)
    shown = capsys.readouterr().out
    assert ("  OpenSpiel's figure is not shown: the file crates/cardshark-algos/tests/data/gone.json is missing. It "
            "is part of the repository, so run this script in a complete copy of it.\n") in shown
    assert "OpenSpiel:" not in shown and "sha256" not in shown and "the published equilibrium: NashConv" in shown
