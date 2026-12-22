"""The training demonstration in examples/ prints what the charter promises. In short: python/close runs it in full."""

import dataclasses
import importlib.util
import re
from pathlib import Path
from types import SimpleNamespace

import numpy as np
import pytest

from cardshark import LinearPolicy, StepLimit, Trainer, TrainingContext, make, solve

SCRIPT = Path(__file__).resolve().parents[2] / "examples/train.py"
SHORT = {"limit": 0.3, "updates_per_look": 3, "iterations": 1_000, "minutes": 0.1}  # a learner that fails ends too


def load():
    spec = importlib.util.spec_from_file_location("train_demo", SCRIPT)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


@pytest.fixture(scope="module")
def demo():
    return load()


def check(shown, limit, seconds):
    """The run starts at 11/24, stops by itself at the first look within the limit, and sampling repeats itself."""
    rule = f"exploitability at most {limit}"
    assert f"  {rule} or {seconds} s\n" in shown and f"  stopped by: {rule}\n" in shown
    assert "This look met the limit." in shown and "The time ran out" not in shown
    first, *between, last = [float(value) for value in re.findall(r"look \d+: .* exploitability (\S+) chips", shown)]
    assert first == pytest.approx(11 / 24, abs=1e-6) and last <= limit < min([first, *between])
    whole, resumed = re.findall(r"^  (?:no pause|resumed): +(\S+ steps, exploitability \S+) chips", shown, re.M)
    assert whole == resumed and "All looks are equal, times apart. All weights are equal, bit for bit.\n" in shown
    one, other = re.findall(r"^  run \d: exploitability (\S+) chips per game$", shown, re.M)
    assert one == other and "policies are equal, bit for bit.\n" in shown


def test_the_demonstration_prints_what_is_promised(demo, capsys):
    demo.main(**SHORT)
    check(capsys.readouterr().out, SHORT["limit"], 6)


def test_a_run_that_only_the_time_stopped_does_not_claim_the_limit(demo, capsys):
    demo.learn(limit=1e-9, updates_per_look=1, minutes=1e-4)
    shown = capsys.readouterr().out
    assert "  stopped by: 0.006 s\n  The time ran out before a look met the limit.\n" in shown
    assert "This look met" not in shown


@pytest.mark.parametrize("change, said", [
    (lambda run: {"looks": run.looks[1:]}, "looks are NOT equal, times apart. All weights are equal, bit for bit."),
    (lambda run: {"policy": LinearPolicy(run.policy.weights + 1e-9)},
     "looks are equal, times apart. All weights are NOT equal."),
])
def test_a_resumed_run_that_differs_is_not_called_equal(demo, capsys, monkeypatch, change, said):
    class Changed(Trainer):
        def run(self):
            resumed, result = bool(self.looks), super().run()
            return dataclasses.replace(result, **change(result)) if resumed else result

    monkeypatch.setattr(demo, "Trainer", Changed)
    demo.interrupt(updates_per_look=1)
    assert said in capsys.readouterr().out


def test_two_policies_that_differ_are_not_called_equal(demo, capsys, monkeypatch):
    seeds = iter((7, 8))
    monkeypatch.setattr(demo, "solve", lambda game, *, seed, **settings: solve(game, seed=next(seeds), **settings))
    demo.sample(1_000)
    assert "policies are NOT equal.\n" in capsys.readouterr().out


def test_the_learner_is_short_and_refuses_too_few_steps_before_the_first_game(demo):
    source = re.search(r"^class Reinforce:.*?\n(?=\n\n)", SCRIPT.read_text(encoding="utf-8"), re.M | re.S)[0]
    assert "def load_state_dict" in source and len([line for line in source.splitlines() if line.strip()]) <= 30
    trainer = Trainer(demo.Reinforce(longest=3), "kuhn", stop=StepLimit(1), num_envs=4, steps_per_env=2,
                      updates_per_look=1)
    with pytest.raises(ValueError, match="^steps_per_env is 2, but Reinforce needs at least 3: "):
        trainer.run()
    assert trainer.looks == ()


def test_the_learner_leaves_out_the_last_rows_even_where_they_are_finished(demo):
    """Of five steps, the last two may miss the end of a game of three decisions: to learn from them is a bias."""
    spec, rows = make("kuhn").spec, (5, 1)

    def learned(changed):
        learner, returns = demo.Reinforce(longest=3), np.ones(rows)
        returns[changed] = 2
        learner.on_start(TrainingContext(spec, 1, 5))
        learner.observe(SimpleNamespace(observation=np.ones((*rows, *spec.observation_spec.shape)), returns=returns,
                                        action_mask=np.full((*rows, 5), [False, True, False, True, False]),
                                        action=np.ones(rows, int), finished=np.ones(rows, bool)))
        learner.update()
        return learner.weights.tolist()

    assert [learned(row) != learned([]) for row in range(5)] == [True, True, True, False, False]
