"""One batch and one update: what the agent sees, what the learner gets, and what is refused."""

import ast
from pathlib import Path

import numpy as np
import pytest

import cardshark
from cardshark import LinearPolicy, Policy, TrainingContext, make_vec
from cardshark.train.collect import Collector, _returns, agent_rng

GAMES = [("kuhn", None), ("kuhn", {"players": 3, "ranks": 4}), ("leduc", None)]
LONGEST = [3, 5, 8]  # the most decisions in one game, as the text of Batch says


class Null:
    """Learns nothing. `agent` is the policy it always returns."""

    def __init__(self, agent=None):
        self.agent, self.batches, self.order = agent, [], []

    def on_start(self, context):
        self.order.append("on_start")
        shape = context.spec.observation_spec.shape[0], context.spec.action_spec.num_actions
        self.agent = self.agent or LinearPolicy(np.zeros(shape))

    def observe(self, batch):
        self.batches.append(batch)
        self.order.append("observe")

    def update(self):
        self.order.append("update")
        return {"batches": np.int64(len(self.batches))}

    def policy(self):
        self.order.append("policy")
        return self.agent

    def state_dict(self):
        return {}

    def load_state_dict(self, state):
        pass


def play(learner, game="kuhn", variant=None, tables=64):
    env = make_vec(game, tables, variant, seed=7)
    collector = Collector(learner, env, 16)
    if learner.agent:
        learner.agent.collector = collector
    collector.start(TrainingContext(env.spec, tables, 16))
    assert [collector.update() for _ in range(3)] == [{"batches": n + 1.0} for n in range(3)]
    assert learner.order == ["on_start", "policy", *["observe", "update", "policy"] * 3]
    return learner.batches


class Recorder(LinearPolicy):
    """Plays at random, writes down what each call shows, and then ruins the arrays it was given."""

    def __init__(self, env):
        super().__init__(np.zeros((env.spec.observation_spec.shape[0], env.spec.action_spec.num_actions)))
        self.calls, self.deals, self.chance = {}, [], []

    def act(self, observation, action_mask, **named):  # nothing else may come
        now, env = self.collector.now, self.collector.env
        self.deals.append([(env.seed, env.origin, env.first_env + int(table), int(game))
                           for table, game in zip(now.env_id, now.game_number, strict=True)])
        for key, *row in zip(now.info_state_key, observation, action_mask, strict=True):
            self.calls.setdefault(key, set()).add(b"".join(part.tobytes() for part in row))
        self.chance.append(named["rng"].bit_generator.state["state"])
        assert list(named) == ["rng"]
        answer = super().act(observation, action_mask, **named)
        observation[...], action_mask[...] = -1, True
        return answer


def one_row_for_each_deal(calls):
    return all(len(set(deals)) == len(deals) for deals in calls)


@pytest.mark.parametrize("game, variant, states", [(*GAMES[0], 12), (*GAMES[1], 48)])
def test_an_agent_sees_what_its_seat_knows_and_nothing_else(game, variant, states):
    recorder = Recorder(make_vec(game, 1, variant))
    ruined, clean = play(Null(recorder), game, variant, 256), play(Null(), game, variant, 256)
    assert len(recorder.calls) == states and all(len(inputs) == 1 for inputs in recorder.calls.values())
    assert one_row_for_each_deal(recorder.deals)
    assert not one_row_for_each_deal([deals + deals[:1] for deals in recorder.deals])  # a mirrored table
    assert recorder.chance == [agent_rng(7, u, t).bit_generator.state["state"] for u in range(3) for t in range(16)]
    # Both play at random with the same chance, so the ruined arrays have reached no batch.
    for ours, theirs in zip(ruined, clean, strict=True):
        for name, array in vars(ours).items():
            assert np.array_equal(array, getattr(theirs, name), equal_nan=name == "returns"), name


@pytest.mark.parametrize("game, variant", GAMES)
def test_a_batch_holds_the_games_of_the_engine(game, variant):
    batches, env = play(Null(), game, variant), make_vec(game, 64, variant, seed=7)
    step = env.reset()
    for number, batch in enumerate(batches):
        finals = []
        for t in range(16):
            before = [(name, getattr(step, name)) for name in ("observation", "action_mask", "current_player")]
            step = env.step(batch.action[t])
            for name, array in before + [(name, getattr(step, name)) for name in ("rewards", "terminated", "truncated")]:
                assert np.array_equal(getattr(batch, name)[t], array), name
            finals += [step.final_observation[n] for n in np.flatnonzero(step.terminated)]
        assert np.array_equal(batch.final_observation_all_seats, finals)
        assert (batch.policy_id == 0).all() and (batch.policy_version == number).all()
        assert batch.env_id.tolist() == list(range(64)) and 0 < batch.finished.mean() < 1
        assert batch.finished[:16 - LONGEST[GAMES.index((game, variant))] + 1].all()
        for t, n in np.ndindex(16, 64):  # `returns` once more, slowly
            ends = np.flatnonzero(batch.terminated[t:, n])
            won = batch.rewards[t:t + ends[0] + 1, n, batch.current_player[t, n]].sum() if len(ends) else np.nan
            assert batch.finished[t, n] == bool(len(ends)) and np.array_equal(batch.returns[t, n], won, equal_nan=True)
        for name, array in vars(batch).items():  # FR-4.3: a framework can take it without a copy
            assert np.shares_memory(np.from_dlpack(array), array) and array.flags.writeable, name
            assert array.dtype in (np.float32, np.int64, bool), name


def test_the_chance_of_an_agent_never_changes():
    rng = agent_rng(1, 0, 0)
    assert rng.bit_generator.seed_seq.entropy == 321898889905582775156827996091307688376
    assert rng.random() == 0.5742777430954916 and agent_rng(1, 30, 15).random() == 0.013667443751480657


class Says(Null):
    def __init__(self, said):
        super().__init__()
        self.said = said

    def update(self):
        return self.said


class Answers:
    def __init__(self, answer, **flags):
        self.answer = answer
        vars(self).update(flags)

    def act(self, observation, action_mask, state=None):
        return self.answer


ASKS = Null()
ASKS.batch_fields = ("joint_action",)


@pytest.mark.parametrize("learner, text", [
    (object(), "object has no method observe, which a learner needs. It needs observe, update, policy, state_dict and "
     "load_state_dict"),
    (ASKS, 'Null asks for the batch_fields "joint_action", which are planned but not available yet. Leave it out'),
    (Null("random"), "policy() returned a str, which has no method act. Return a cardshark.Policy or another agent"),
    (Null(Answers(None, stateful=True)), "Answers says stateful = True, but agents with memory are planned and not "
     "available yet. Leave it out and decide from the observation alone"),
    (Null(Answers(np.zeros(64, int))), "act returned an array, but must return two things: the actions and None"),
    (Null(Answers((np.zeros(64, int), 1))), "act returned a state, but agents with memory are planned and not available "
     "yet. Return the actions and None"),
    (Says(None), "update returned None, but must return a dict of numbers; {} is allowed"),
    (Says({"loss": "high"}), "update()[\"loss\"] is 'high', but must be a number"),
])
def test_what_cannot_train_is_refused(learner, text):
    with pytest.raises(ValueError) as refused:
        env = make_vec("kuhn", 64, seed=7)
        collector = Collector(learner, env, 16)
        collector.start(TrainingContext(env.spec, 64, 16))
        collector.update()
    assert str(refused.value) == text


def test_the_package_asks_for_no_ml_library():
    asked = set()
    for file in Path(cardshark.__file__).parent.rglob("*.py"):
        for node in ast.walk(ast.parse(file.read_text(encoding="utf-8"))):
            if isinstance(node, ast.Import | ast.ImportFrom):
                names = [getattr(node, "module", None) or name.name for name in node.names]
                asked |= {name.split(".")[0] for name in names}
    assert "numpy" in asked and not asked & {"torch", "jax", "tensorflow"}


def test_what_is_won_before_the_end_of_a_game_counts_from_its_step_on():
    """No game pays before its end yet; trick games will. The first game ends at step 2, the second not at all."""
    won = np.array([1, 2, 4, 8, 16], np.float32)
    rewards = np.stack([np.stack([won, 10 * won], axis=1)] * 2, axis=1)  # seat 1 wins ten times as much, at both tables
    over = np.arange(5)[:, None].repeat(2, axis=1) == 2
    seat = np.array([[0, 0], [0, 1], [0, 0], [0, 1], [0, 0]])  # table 0: always seat 0; table 1: in turn
    returns, finished = _returns(rewards, over, seat)
    assert np.array_equal(returns, [[7, 7], [6, 60], [4, 4], [np.nan] * 2, [np.nan] * 2], equal_nan=True)
    assert np.array_equal(finished, [[True] * 2] * 3 + [[False] * 2] * 2)
