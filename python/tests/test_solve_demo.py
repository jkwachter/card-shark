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


def figures(shown, before):
    """The numbers printed right after `before`, on the same line."""
    line = re.search(re.escape(before) + "(.*)", shown).group(1)
    return [float(number) for number in re.findall(r"-?\d+\.\d+(?:e[-+]\d+)?", line)]


def test_the_demonstration_prints_the_promised_figures(demo, capsys):
    demo.main()
    shown = capsys.readouterr().out
    assert ("OpenSpiel's figures: open_spiel 2.0.2, from\n  crates/cardshark-algos/tests/data/openspiel-2.0.2.json\n"
            "  sha256 e5ef45d7d745cef95d42e7af27f68c88c0908c1e3af97ec61e28df4997f2dbde\n") in shown
    # The promise, -1/18 and exploitability at most 1e-6, only PCFR+ keeps; CFR+ and DCFR come near 1e-5.
    for algorithm, value, exploitable in (("cfr+", 1e-6, 1e-5), ("dcfr", 1e-6, 1e-5), ("pcfr+", 1e-12, 1e-6)):
        row = figures(shown, f"  {algorithm:<6}")
        assert abs(row[0] + 1 / 18) <= value and row[2] <= exploitable
    assert abs(figures(shown, "exploitability, their mean:")[0] - 11 / 24) <= 1e-12
    for agree in ("0.458333333333; OpenSpiel: 0.458333333333\n", "2.37361111111; OpenSpiel: 2.37361111111\n"):
        assert agree in shown
    assert abs(figures(shown, "the published equilibrium: NashConv")[0]) <= 1e-12
    for ours, published in zip(figures(shown, "values for seats 0, 1, 2:"), (-7 / 240, -1 / 48, 1 / 20), strict=True):
        assert abs(ours - published) <= 5e-7
    assert figures(shown, "iterations: exploitability")[0] <= 1e-3 and "not a measurement)" in shown


def test_a_missing_file_is_said_plainly_and_the_rest_still_runs(demo, capsys, monkeypatch):
    monkeypatch.setattr(demo, "OPENSPIEL", demo.TOP / "crates/cardshark-algos/tests/data/gone.json")
    demo.main(iterations=100, target=0.5)
    shown = capsys.readouterr().out
    assert ("  OpenSpiel's figure is not shown, because this file is missing:\n  crates/cardshark-algos/tests/data/"
            "gone.json\n  It is part of the repository: run this script in a complete copy of it.\n") in shown
    assert "OpenSpiel:" not in shown and "sha256" not in shown and "the published equilibrium: NashConv" in shown
