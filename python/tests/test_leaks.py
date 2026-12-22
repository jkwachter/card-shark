"""An agent and a learner are given what they may know, and nothing that tells hidden cards.

All runs have one seed, and each another table number. So only the cards differ. Wherever two runs look the
same to the seat that decides, everything handed over must be the same, byte for byte.
"""

import gc
import pickle
from types import ModuleType
from zlib import crc32

import numpy as np
import pytest

from cardshark import Policy, TrainingContext, make_vec
from cardshark._native import Tables
from cardshark.train.collect import Collector

SEED, STEPS = 0x5EED_0F_A_BAD_DEA1, 6
DECISION = {"observation", "action_mask", "current_player", "action", "policy_id", "policy_version"}
# What followed. A learner may know it once the game is over, though it can tell hidden cards.
AFTERWARDS = {"rewards", "terminated", "truncated", "returns", "finished"}


def reachable(*given):
    """All that these objects lead to, except through a module, a class or the global names of a function."""
    found, todo = {}, list(given)
    while todo:
        thing = todo.pop()
        if id(thing) not in found and not isinstance(thing, (type, ModuleType)):
            found[id(thing)] = thing
            inside = [getattr(thing, name, None) for name in ("__closure__", "__defaults__", "__self__", "base")]
            todo += inside if hasattr(thing, "__globals__") else inside + gc.get_referents(thing)
    return found.values()


def tells_all(found):
    """Whether the tables are there, whose actions give away every hand with the seed, or the seed."""
    return any(isinstance(thing, Tables) or isinstance(thing, (int, np.integer)) and thing == SEED
               or isinstance(thing, np.ndarray) and SEED in thing
               or isinstance(thing, (str, bytes)) and str(SEED) in str(thing) for thing in found)


def taken(*given):
    found = reachable(given)
    assert not tells_all(found)
    return pickle.dumps(given), [thing.tobytes() for thing in found if isinstance(thing, np.ndarray)]


class Recorder(Policy):
    """An agent and its learner in one. It keeps what it is given as bytes."""

    def __init__(self):
        self.starts, self.acts, self.asked, self.batches = [], [], [], []

    def on_start(self, *given, **named):
        self.starts.append(taken(given, named))

    def act(self, *given, **named):
        assert set(vars(self)) == {"starts", "acts", "asked", "batches"}  # nobody put anything into the agent
        self.acts.append(taken(given, named))
        return super().act(*given, **named)

    def probabilities(self, *given, **named):
        self.asked.append(taken(given, named))
        observation, mask = given
        scores = mask * np.random.default_rng(crc32(observation.tobytes())).random(mask.shape)
        return scores / scores.sum(1, keepdims=True)

    def observe(self, *given, **named):
        taken(given, named)
        self.batches += given

    def policy(self):
        return self

    def update(self):
        return {}

    state_dict = load_state_dict = update


@pytest.mark.parametrize("game, variant", [("kuhn", {"players": 3, "ranks": 4}), ("leduc", None)])
def test_nothing_tells_hidden_cards(game, variant):
    same, ends = {}, {}
    for table in range(30):
        env, engine = (make_vec(game, 1, variant, seed=SEED, first_env=table) for _ in range(2))
        recorder, step, running = Recorder(), engine.reset(), []
        assert tells_all(reachable(step)) and tells_all(reachable(env.seed))  # the search is not blind
        collector = Collector(recorder, env, STEPS)
        collector.start(TrainingContext(env.spec, 1, STEPS))
        assert same.setdefault("on_start", recorder.starts) == recorder.starts
        for call in range(2 * STEPS):
            t = call % STEPS
            if t == 0:
                collector.update()
                batch = vars(recorder.batches[-1])
                assert all(array.base is None for array in batch.values())  # no memory behind them
                over = batch["terminated"] | batch["truncated"]
                assert set(batch) == DECISION | AFTERWARDS | {"final_observation_all_seats", "env_id"}
                assert len(batch["final_observation_all_seats"]) == over.sum() and batch["env_id"] == [0]
            fields = DECISION if batch["finished"][t] else DECISION | AFTERWARDS
            given = {name: batch[name][t].tobytes() for name in fields}
            given |= {"act": recorder.acts[call], "probabilities": recorder.asked[call]}
            running.append((call, step.info_state_key[0]))
            for name, value in given.items():
                assert same.setdefault((name, *running[-1]), value) == value, name
            step = engine.step(batch["action"][t])
            if step.terminated:
                for state in running:
                    ends.setdefault(state, set()).add(step.final_observation.tobytes())
                running = []
    # Equal states choose alike here, so different ends show that the hidden cards differed.
    assert len({key for (_, key), finals in ends.items() if len(finals) > 1}) >= 20
