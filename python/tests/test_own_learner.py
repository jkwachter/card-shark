"""The learner of examples/train.py, which users copy, learns Kuhn through the public names."""

import importlib.util
from pathlib import Path

import numpy as np
import pytest

from cardshark import (ExploitabilityAtMost, StepLimit, TabularPolicy, Trainer, TrainingContext, exploitability,
                       make_vec)
from cardshark.train.collect import Collector

SCRIPT = Path(__file__).resolve().parents[2] / "examples/train.py"
spec = importlib.util.spec_from_file_location("train_demo", SCRIPT)
example = importlib.util.module_from_spec(spec)
spec.loader.exec_module(example)


def test_the_learner_learns():  # that it has at most 30 lines, test_train_demo checks
    env, learner, shown = make_vec("kuhn", 128, seed=1), example.Reinforce(longest=3), {}
    collector = Collector(learner, env, 16)
    collector.start(TrainingContext(env.spec, 128, 16))
    for _ in range(3):  # every information state comes up
        now = collector.now
        shown |= {key: row for key, *row in zip(now.info_state_key, now.observation, now.action_mask)}
        collector.update()
    observation, action_mask = (np.array(part) for part in zip(*shown.values()))

    def exploitable():
        rows = learner.policy().probabilities(observation, action_mask)
        return exploitability(TabularPolicy(env.spec, list(shown), rows)).value

    before = exploitable()
    for _ in range(20):
        collector.update()
    assert exploitable() < 0.75 * before, (before, exploitable())


def test_a_run_ends_by_itself_once_its_policy_is_good_enough(limit=0.1):  # 0.05 takes 1 to 2 s: python/close
    """The run that we show a user. Its seconds and weights differ between computers, so none is named here."""
    enough = ExploitabilityAtMost(limit)
    result = Trainer(example.Reinforce(longest=3), "kuhn", seed=1, num_envs=256, steps_per_env=16, updates_per_look=25,
                     stop=enough | StepLimit(3_000_000)).run()  # ends a run that does not learn
    values = [look.figures["exploitability"].value for look in result.looks]
    assert result.stopped_by == (enough,) and values[0] == pytest.approx(11 / 24)
    assert values[-1] <= limit < min(values[:-1]), values
    assert exploitability(TabularPolicy.from_policy(make_vec("kuhn", 1).spec, result.policy)).value == values[-1]
