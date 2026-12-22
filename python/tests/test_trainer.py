"""The loop of a run: when it looks, what a look says, why it stops, and what an interruption leaves."""

from dataclasses import replace
from types import SimpleNamespace

import numpy as np
import pytest

from cardshark import LinearPolicy, Look, TabularPolicy, Trainer, TrainingContext, exploitability, make_vec, solve
from cardshark.train import trainer as module
from cardshark.train.rules import StoppingRule

SETTINGS = {"num_envs": 8, "steps_per_env": 4, "updates_per_look": 2, "seed": 7}
UPDATE = ["observe", "update", "policy"]


class Script(StoppingRule):
    """A learner that learns nothing and a stopping rule in one: `calls` tells who was asked, and in what order.

    until  The rule is met at this look.
    fails  Raise this error at the second call with this name.
    """

    def __init__(self, until=2, limits=(None, None), needs=(), fails=(None, None)):
        self.until, self.given, self.figures, self.fails = until, limits, needs, fails
        self.calls, self.batches, self.shown = [], [], []

    def call(self, name):
        self.calls.append(name)
        if name == self.fails[0] and self.calls.count(name) == 2:
            raise self.fails[1]

    def on_start(self, context):
        self.call("on_start")
        self.context, spec = context, context.spec
        self.weights = np.zeros((spec.observation_spec.shape[0], spec.action_spec.num_actions))

    def observe(self, batch):
        self.call("observe")
        self.batches.append(batch)

    def update(self):
        self.call("update")
        self.weights = self.weights + 1  # still plays at random
        return {"batches": len(self.batches), "none": np.nan}

    def policy(self):
        self.call("policy")
        return LinearPolicy(self.weights)

    state_dict = load_state_dict = dict  # nobody asks for them yet

    def check(self, spec):
        self.call("check")

    def limits(self):
        self.call("limits")
        return self.given

    def needs(self, number):
        self.call("needs")
        return dict.fromkeys(self.figures, 0.0)

    def met(self, looks):
        self.call("met")
        assert [look.number for look in looks] == list(range(len(looks)))
        return (self, self) if len(looks) > self.until else ()

    def to_dict(self):
        return {"until": self.until}

    def show(self, look):
        self.call("show")
        self.shown.append(look)

    def train(self, **settings):
        return Trainer(self, "kuhn", **{"stop": self, "on_evaluate": self.show} | SETTINGS | settings)


@pytest.mark.parametrize("told", [True, False])
def test_a_look_falls_after_a_number_of_updates_and_never_by_the_clock(monkeypatch, told):
    script, ticks = Script(), []

    def clock():  # each reading a day later than the one before
        script.call("clock")
        ticks.append(86_400.0 * len(ticks) + 5)
        return ticks[-1]

    monkeypatch.setattr(module, "time", SimpleNamespace(perf_counter=clock))
    trainer = script.train(on_evaluate=script.show if told else None)
    assert script.calls == ["check", "limits"]
    result = trainer.run()
    look, again = ["needs", "clock", "met", *["show"] * told], ["policy"] * told  # only if the run goes on
    assert script.calls[2:] == ["clock", "on_start", "policy", *2 * [*look, *again, *2 * UPDATE], *look]
    assert result.looks == (tuple(script.shown) or result.looks) and [
        (seen.number, seen.updates, seen.steps, seen.seconds, seen.metrics.get("batches")) for seen in result.looks
    ] == [(0, 0, 0, 86_400, None), (1, 2, 64, 2 * 86_400, 2), (2, 4, 128, 3 * 86_400, 4)]
    assert result.stopped_by == (script, script) and result.seed == 7 and (result.policy.weights == 4).all()
    segment, = trainer._segments
    assert (segment["first_look"], segment["stop"], segment["stopped_by"]) == (0, {"until": 2}, [{"until": 2}] * 2)
    assert segment["numpy"] == np.__version__ and segment["processor"]


@pytest.mark.parametrize("variant", [None, {"players": 3, "ranks": 4}])
def test_the_games_are_those_of_the_engine(variant):
    script = Script()
    script.train(variant=variant).run()
    env = make_vec("kuhn", 8, variant, seed=7)
    step = env.reset()
    for batch in script.batches:
        for t, action in enumerate(batch.action):
            assert np.array_equal(batch.observation[t], step.observation)
            step = env.step(action)
            assert np.array_equal(batch.rewards[t], step.rewards)
    assert len(script.batches) == 4 and script.context.spec == env.spec


def test_looking_changes_nothing_in_the_games_that_follow():
    often, seldom = Script(until=4), Script(until=1)
    looks = often.train(updates_per_look=1).run().looks
    assert seldom.train(updates_per_look=4).run().looks == (looks[0], replace(looks[4], number=1))
    for one, other in zip(often.batches, seldom.batches, strict=True):
        assert np.array_equal(one.action, other.action) and np.array_equal(one.observation, other.observation)


def test_a_rule_met_at_look_0_stops_the_run_before_a_game_is_played():
    script = Script(until=0)
    result = script.train(seed=None).run()
    assert not script.batches and len(result.looks) == 1 and (result.policy.weights == 0).all()
    assert Script(until=0).train(seed=None).run().seed != result.seed


@pytest.mark.parametrize("limit, steps", [(None, None), (1, 64), (64, 64), (65, 128)])
def test_the_learner_is_told_the_look_at_which_a_limit_ends_the_run(limit, steps):
    script = Script(0, (limit, 9.5))
    script.train().run()
    assert script.context == TrainingContext(script.context.spec, 8, 4, steps, 9.5)


@pytest.mark.parametrize("error", [KeyboardInterrupt(), ValueError("exploitability is nan at look 1")])
@pytest.mark.parametrize("name", ["observe", "update", "policy", "needs", "met", "show"])
def test_after_an_interruption_a_trainer_refuses_to_go_on_and_every_look_shown_is_whole(name, error):
    script, whole = Script(fails=(name, error)), Script().train().run()
    trainer = script.train()
    with pytest.raises(type(error)) as raised:
        trainer.run()
    assert raised.value is error and script.shown == list(whole.looks[:1])
    assert trainer.looks == whole.looks[:1 if name != "show" else 2]  # judged, but never shown
    with pytest.raises(AttributeError):
        trainer.looks = ()
    calls = len(script.calls)
    with pytest.raises(RuntimeError, match="^a Trainer runs once, and this one saved nothing. Start a new one, with checkpoint_dir "):
        trainer.run()
    assert len(script.calls) == calls


def test_a_figure_is_made_from_the_policy_as_it_is_at_the_look(monkeypatch):
    asked, table = [], TabularPolicy.uniform("kuhn")
    monkeypatch.setattr(TabularPolicy, "from_policy", raising=False, value=staticmethod(
        lambda spec, policy: asked.append((spec, policy.weights[0, 0])) or table))
    script = Script(needs=("exploitability",))
    looks = script.train().run().looks
    assert asked == [(script.context.spec, updates) for updates in (0, 2, 4)]
    assert [look.figures["exploitability"].value for look in looks] == [pytest.approx(11 / 24)] * 3


def test_the_tables_play_the_policy_that_the_last_update_left(monkeypatch):
    played, act = [], LinearPolicy.act
    monkeypatch.setattr(LinearPolicy, "act", lambda self, *given, **named: (
        played.append(self.weights[0, 0]) or act(self, *given, **named)))
    Script().train().run()
    assert played == [updates for updates in range(4) for _step in range(4)]


def test_what_a_callback_changes_plays_at_once_but_belongs_to_no_figure(monkeypatch):
    measured, script = [], Script(needs=("exploitability",))
    monkeypatch.setitem(module.FIGURES, "exploitability", lambda spec, policy: measured.append(policy.weights[0, 0]))
    monkeypatch.setattr(script, "show", lambda look: setattr(script, "weights", script.weights + 10))
    played, act = [], LinearPolicy.act
    monkeypatch.setattr(LinearPolicy, "act", lambda self, *given, **named: (
        played.append(self.weights[0, 0]) or act(self, *given, **named)))
    result = script.train().run()
    assert measured == [0, 12, 24] and played[::4] == [10, 11, 22, 23] and result.policy.weights[0, 0] == 24


def test_the_seed_of_an_interrupted_run_repeats_it_from_the_start():
    script, again = Script(fails=("show", KeyboardInterrupt())), Script()
    trainer = script.train(seed=None)
    seed = trainer.seed
    with pytest.raises(KeyboardInterrupt):
        trainer.run()
    result = again.train(seed=trainer.seed).run()
    assert result.looks[:2] == trainer.looks and result.seed == trainer.seed == seed
    for one, other in zip(script.batches, again.batches[:2], strict=True):
        assert np.array_equal(one.observation, other.observation) and np.array_equal(one.action, other.action)
    with pytest.raises(AttributeError):
        trainer.seed = 1


def test_looks_are_equal_if_all_but_their_seconds_is_equal():
    figure = exploitability(solve("kuhn", "cfr+", iterations=10).average_policy)
    look = Look(6, 150, 614_400, 20.04, {"exploitability": figure}, {"loss": np.nan})
    assert look == replace(look, seconds=1.0, metrics={"loss": float("nan")}) and look != 6
    for other in ({"number": 5}, {"updates": 1}, {"steps": 1}, {"figures": {}}, {"metrics": {}}, {"metrics": {"loss": 1.0}}):
        assert look != replace(look, **other)
    assert str(look) == f"look 6: 614,400 steps, 20.0 s, {figure}"


@pytest.mark.parametrize("wrong, text", [
    ({"stop": 0.05}, "stop is 0.05, but must be a stopping rule, such as ExploitabilityAtMost(0.05) or StepLimit(1_000_000)"),
    ({"stop": Script}, f"stop is {Script!r}, but must be a stopping rule, such as ExploitabilityAtMost(0.05) or "
     "StepLimit(1_000_000)"),
    ({"opponents": []}, "opponents is planned but not available yet: the policy plays in every seat. Leave it out"),
    ({"steps_per_env": 0}, "steps_per_env is 0, but must be a whole number of at least 1"),
    ({"updates_per_look": 2.5}, "updates_per_look is 2.5, but must be a whole number of at least 1"),
    ({"seed": [1, 2]}, "seed is [1, 2], but must be a whole number from 0 to 18446744073709551615"),
])
def test_what_no_run_can_use_is_refused_before_it_starts(wrong, text):
    with pytest.raises(ValueError) as refused:
        Trainer(Script(), "kuhn", **{"stop": Script()} | SETTINGS | wrong)
    assert str(refused.value) == text
