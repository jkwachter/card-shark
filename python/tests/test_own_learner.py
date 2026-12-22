"""The learner that a user writes, in at most 30 lines, learns Kuhn through the public names."""

import inspect

import numpy as np
import pytest

from cardshark import (ExploitabilityAtMost, LinearPolicy, StepLimit, TabularPolicy, Trainer, TrainingContext,
                       exploitability, make_vec)
from cardshark.train.collect import Collector


class Reinforce:
    def __init__(self, rate=1.0, entropy=0.1, longest=3):  # the most decisions in one game
        self.rate, self.entropy, self.longest = rate, entropy, longest

    def on_start(self, context):
        spec = context.spec
        self.weights = np.zeros((spec.observation_spec.shape[0], spec.action_spec.num_actions))

    def observe(self, batch):
        self.batch = batch

    def update(self):
        b, use = self.batch, self.batch.finished.copy()
        use[len(use) - self.longest + 1:] = False  # of these rows, only some are finished: a bias
        seen, action, rows = b.observation[use], b.action[use], np.arange(use.sum())
        chances = self.policy().probabilities(seen, b.action_mask[use])
        won = b.returns[use] - self.entropy * np.log(chances[rows, action])
        errors = np.eye(chances.shape[1])[action] - chances
        self.weights = self.weights + self.rate * seen.T @ (errors * won[:, None]) / len(rows)
        return {"mean_return": won.mean()}

    def policy(self):
        return LinearPolicy(self.weights)

    def state_dict(self):
        return {"weights": self.weights, "rate": self.rate, "entropy": self.entropy, "longest": self.longest}

    def load_state_dict(self, state):
        vars(self).update(state)


def test_the_learner_has_at_most_30_lines_and_learns():
    lines = [line for line in inspect.getsource(Reinforce).splitlines() if line.strip()]
    assert len(lines) <= 30  # what we promise a user
    env, learner, shown = make_vec("kuhn", 128, seed=1), Reinforce(), {}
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
    assert exploitable() < 0.75 * before, (len(lines), before, exploitable())


def test_a_run_ends_by_itself_once_its_policy_is_good_enough(limit=0.1):  # 0.05 takes 1 to 2 s: python/close
    """The run that we show a user. Its seconds and weights differ between computers, so none is named here."""
    enough = ExploitabilityAtMost(limit)
    result = Trainer(Reinforce(), "kuhn", seed=1, num_envs=256, steps_per_env=16, updates_per_look=25,
                     stop=enough | StepLimit(3_000_000)).run()  # ends a run that does not learn
    values = [look.figures["exploitability"].value for look in result.looks]
    assert result.stopped_by == (enough,) and values[0] == pytest.approx(11 / 24)
    assert values[-1] <= limit < min(values[:-1]), values
    assert exploitability(TabularPolicy.from_policy(make_vec("kuhn", 1).spec, result.policy)).value == values[-1]
