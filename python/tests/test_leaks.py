"""What an agent and a learner are given depends on what they may know, and on nothing else.

Many runs have one seed and another table number each. So the cards differ, and all else is equal, also the
chance of the agent. Wherever two of them look the same to the seat that decides, everything handed over must
be the same, byte for byte.
"""

import gc
import pickle
import types
from zlib import crc32

import numpy as np
import pytest

from cardshark import Policy, TrainingContext, make_vec
from cardshark._native import Tables
from cardshark.train.collect import Collector

SEED, STEPS = 0x5EED_0F_A_BAD_DEA1, 6
# For the learner alone: what followed from an action. It may tell hidden cards once the game is over.
AFTERWARDS = {"rewards", "terminated", "truncated", "returns", "finished"}
DECISION = {"observation", "action_mask", "current_player", "action", "policy_id", "policy_version"}


def reachable(*given):
    """All that Python can get from these objects, but for modules, classes and the global names of functions."""
    found, todo = {}, list(given)
    while todo:
        thing = todo.pop()
        if id(thing) in found or isinstance(thing, (type, types.ModuleType)):
            continue
        found[id(thing)] = thing
        if isinstance(thing, types.FunctionType):
            todo += [thing.__closure__, thing.__defaults__, thing.__kwdefaults__, thing.__dict__]
        else:
            todo += gc.get_referents(thing) + [getattr(thing, "__self__", None), getattr(thing, "base", None)]
    return found.values()


def tells_all(found):
    """Whether the tables are among these objects, or the seed. Together they give away every hand."""
    return any(isinstance(thing, Tables) or type(thing) is int and thing == SEED for thing in found)


def taken(*given):
    """What an agent or a learner is given, as bytes, because the arrays may change later."""
    found = reachable(*given)
    assert not tells_all(found)
    return pickle.dumps(given), [thing.tobytes() for thing in found if isinstance(thing, np.ndarray)]


class Recorder(Policy):
    """An agent and its learner in one, which keeps all it is given."""

    def __init__(self):
        self.calls, self.asked, self.batches = [], [], []

    def on_start(self, *given, **named):
        taken(given, named)

    def act(self, *given, **named):
        self.calls.append(taken(given, named))
        return super().act(*given, **named)

    def probabilities(self, *given, **named):
        self.asked.append(taken(given, named))
        observation, mask = given
        scores = mask * np.random.default_rng(crc32(observation.tobytes())).random(mask.shape)  # many ways to play
        return scores / scores.sum(1, keepdims=True)

    def observe(self, *given, **named):
        taken(given, named)
        self.batches += given

    def update(self):
        return {}

    state_dict = update

    def load_state_dict(self, state):
        raise AssertionError("nothing is resumed here")

    def policy(self):
        return self


@pytest.mark.parametrize("game, variant, runs, states", [
    ("kuhn", {"players": 3, "ranks": 4}, 30, 20), ("leduc", None, 30, 20)])
def test_what_looks_the_same_is_the_same(game, variant, runs, states):
    same, ends = {}, {}
    for table in range(runs):
        env, engine = (make_vec(game, 1, variant, seed=SEED, first_env=table) for _ in range(2))
        recorder, step, open_rows = Recorder(), engine.reset(), []
        assert tells_all(reachable(step)) and tells_all(reachable([env.seed]))  # so the search is not blind
        collector = Collector(recorder, env, STEPS)
        collector.start(TrainingContext(env.spec, 1, STEPS))
        for update in range(2):
            collector.update()
            batch = vars(recorder.batches[update])
            assert set(batch) == DECISION | AFTERWARDS | {"final_observation_all_seats", "env_id"}
            assert len(batch["final_observation_all_seats"]) == (batch["terminated"] | batch["truncated"]).sum()
            for t in range(STEPS):
                fields = DECISION if batch["finished"][t, 0] else DECISION | AFTERWARDS
                call = update * STEPS + t
                given = {name: batch[name][t, 0].tobytes() for name in fields}
                given |= {"act": recorder.calls[call], "probabilities": recorder.asked[call], "env_id": batch["env_id"].tobytes()}
                state = call, step.info_state_key[0]
                open_rows.append(state)
                for name, now in given.items():
                    assert same.setdefault((state, name), now) == now, name
                step = engine.step(batch["action"][t])
                if step.terminated[0]:
                    for state in open_rows:
                        ends.setdefault(state, set()).add(step.final_observation.tobytes())
                    open_rows = []
    # Equal states choose alike here, so two different ends show that hidden cards differed.
    differed = {key for (_, key), finals in ends.items() if len(finals) > 1}
    assert len(differed) >= states
