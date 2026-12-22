"""A run that saves itself and goes on later: equal bit for bit, and refused by name where it cannot be."""

import hashlib
import importlib.util
import json
import os
import pickle
import shutil
import subprocess
import sys
from pathlib import Path

import numpy as np
import pytest

from cardshark import ExploitabilityAtMost, LinearPolicy, StepLimit, Trainer
from cardshark.train import checkpoint, trainer
from cardshark.train.checkpoint import FILE, NEW, difference, pack, pack_state, unpack

SETTINGS = {"num_envs": 16, "steps_per_env": 5, "updates_per_look": 1, "seed": 987_654_321}
STEPS = 16 * 5
KUHN, KUHN3, LEDUC = ("kuhn", None), ("kuhn", {"players": 3, "ranks": 4}), ("leduc", None)


class Full:
    """Has all that can get lost: chance in `update`, arrays changed in place, whole numbers as keys, a scalar
    of NumPy. `seen` holds a hash of each batch."""

    def __init__(self):
        self.seen = []

    def on_start(self, context):
        self.context, self.rate, self.rng = context, np.float32(0.5), np.random.default_rng(3)
        self.weights = np.zeros((context.spec.observation_spec.shape[0], context.spec.action_spec.num_actions))
        self.slots = {0: np.zeros_like(self.weights), 1: [0, None, (True, "x")]}

    def observe(self, batch):
        self.batch = batch
        self.seen.append(hashlib.sha256(b"".join(value.tobytes() for value in vars(batch).values())).hexdigest())

    def update(self):
        b, use = self.batch, self.batch.finished
        gain = b.observation[use].T @ (np.eye(self.weights.shape[1])[b.action[use]] * b.returns[use][:, None]) / 50
        self.slots[0] *= 0.9
        self.slots[0] += gain + self.rng.normal(size=gain.shape) / 10
        self.weights += self.rate * self.slots[0]
        self.slots[1][0] += 1
        self.rate *= np.float32(0.99)
        return {"gain": gain.sum(), "none": np.nan}

    def policy(self):
        return LinearPolicy(self.weights)

    def state_dict(self):
        return {"weights": self.weights, "slots": self.slots, "rate": self.rate, "rng": self.rng.bit_generator.state}

    def load_state_dict(self, state):
        self.rng.bit_generator.state = state.pop("rng")
        vars(self).update(state)


class Forgets(Full):
    """Hides its momentum in itself."""

    def state_dict(self):
        return super().state_dict() | {"slots": None}

    def load_state_dict(self, state):
        super().load_state_dict(state | {"slots": self.slots})


ELSEWHERE = {}


class Elsewhere(Forgets):
    """Hides its momentum in its module, where only a new process misses it."""

    def on_start(self, context):
        super().on_start(context)
        self.slots = ELSEWHERE.setdefault("slots", self.slots)


def train(learner, folder, game=KUHN, looks=4, **settings):
    settings.setdefault("stop", StepLimit(STEPS * looks))
    return Trainer(learner, *game, checkpoint_dir=folder, **SETTINGS | settings)


def ends(trainer_, learner):
    """All that must be equal at the end of a run, however often it paused."""
    result = trainer_.run()
    state, arrays = pack_state(learner)
    return (learner.seen, repr(result.stopped_by), result.policy.weights.tobytes(), json.dumps(state),
            [array.tobytes() for array in arrays], result.seed, [repr(look).split("seconds")[0] for look in result.looks],
            [repr(look.figures) + repr(look.metrics) for look in result.looks])


def later(whole, updates):
    return whole[0][updates:], *whole[1:]


def saved(folder):
    with np.load(folder / FILE) as parts:
        return {name: parts[name] for name in parts.files}


def change(folder, how):
    """Rewrite the file as `how` changes its content: the parts beside `run`, and `run` unpacked."""
    parts = saved(folder)
    content = json.loads(parts.pop("text").tobytes())
    content["run"] = unpack(content["run"], [])
    how(content)
    if "run" in content:
        content["run"] = pack(content["run"], "run", [])
    np.savez(folder / FILE, text=np.frombuffer(json.dumps(content).encode(), np.uint8), **parts)


@pytest.fixture
def paused(tmp_path):
    """A run of Kuhn that was interrupted after look 2, and the end of the same run without a pause."""
    learner = Full()
    run = train(learner, tmp_path / "run")
    run._on_evaluate = lambda look: look.number == 3 and (_ for _ in ()).throw(KeyboardInterrupt)
    with pytest.raises(KeyboardInterrupt):
        run.run()
    whole = Full()
    return tmp_path / "run", ends(train(whole, None), whole)


@pytest.mark.parametrize("game, every, looks, figures", [(KUHN, 1, 8, True), (KUHN3, 1, 8, False), (LEDUC, 2, 4, False)])
def test_a_run_resumed_at_any_look_ends_like_one_that_never_stopped(tmp_path, game, every, looks, figures):
    rule = StepLimit(STEPS * looks * every)
    rule = ExploitabilityAtMost(1e-9) | rule if figures else rule
    settings = {"game": game, "stop": rule, "updates_per_look": every}
    learner, saving = Full(), Full()
    whole = ends(train(learner, None, **settings), learner)
    run = train(saving, tmp_path / "run", **settings)
    # The save of a look comes after this call, so it finds the one of the look before.
    run._on_evaluate = lambda look: look.number and shutil.copytree(tmp_path / "run", tmp_path / str(look.number - 1))
    assert ends(run, saving) == whole  # saving changes nothing
    shutil.copytree(tmp_path / "run", tmp_path / str(looks))
    for number in range(looks + 1):
        games = json.loads(saved(tmp_path / str(number))["text"].tobytes())["unfinished"]["actions"]
        assert any(games) == (number > 0)
        learner = Full()
        resumed = Trainer.resume(tmp_path / str(number), learner)
        assert len(resumed.looks) == number + 1 and resumed.seed == SETTINGS["seed"]
        assert ends(resumed, learner) == later(whole, number * every)
        assert [part["first_look"] for part in resumed._segments] == [0, number + 1]


def test_in_a_new_process_too_and_hidden_state_is_seen(paused, tmp_path):
    (folder, whole), rule = paused, StepLimit(STEPS * 4)
    for kind in (Forgets, Elsewhere):
        ELSEWHERE.clear()
        learner = kind()
        end = ends(train(learner, None), learner)
        ELSEWHERE.clear()
        train(kind(), tmp_path / kind.__name__, looks=2).run()
        learner = kind()
        hidden = ends(Trainer.resume(tmp_path / kind.__name__, learner, stop=rule), learner) == later(end, 2)
        assert hidden == (kind is Elsewhere)  # only a new process sees what lies in a module
    code = ("import sys, importlib.util as u; s = u.spec_from_file_location('own', sys.argv[1]); m = u.module_from_spec(s); "
            "s.loader.exec_module(m); learner = getattr(m, sys.argv[2])(); "
            "print(m.digest(m.ends(m.Trainer.resume(sys.argv[3], learner, stop=m.StepLimit(m.STEPS * 4)), learner)))")
    started = [subprocess.Popen([sys.executable, "-c", code, __file__, *words], stdout=subprocess.PIPE, text=True)
               for words in (["Full", folder], ["Elsewhere", tmp_path / "Elsewhere"])]
    good, bad = [one.communicate()[0].strip() for one in started]
    assert good == digest(later(whole, 2)) and len(bad) == 64 and bad != digest(later(end, 2))


def digest(end):
    return hashlib.sha256(repr(end).encode()).hexdigest()
