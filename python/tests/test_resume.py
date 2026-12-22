"""A run that is interrupted and resumed ends like one without a pause. Written before the code that resumes."""

from hashlib import sha256
from types import SimpleNamespace

import numpy as np
import pytest

from cardshark import LinearPolicy, TimeLimit, Trainer
from cardshark.train import trainer as module

SETTINGS = {"num_envs": 8, "steps_per_env": 4, "updates_per_look": 2, "seed": 7}


class Walker:
    """Each batch bends its way, so that one wrong action shows in all that follows. Each update calls `works`."""

    def __init__(self, works=lambda number: None): self.works = works
    def policy(self): return LinearPolicy(self.state["weights"].copy())
    def state_dict(self): return self.state
    def load_state_dict(self, state): self.state = state

    def on_start(self, context):
        shape = context.spec.observation_spec.shape[0], context.spec.action_spec.num_actions
        self.state = {"weights": np.zeros(shape), "rate": 1.0, "number": 0, "seen": ""}

    def observe(self, batch):
        self.batch = sha256(self.state["seen"].encode() + batch.observation.tobytes() + batch.action.tobytes())

    def update(self):
        self.works(self.state["number"] + 1)
        self.state |= {"number": self.state["number"] + 1, "seen": self.batch.hexdigest()}
        steps = np.resize(np.frombuffer(self.batch.digest(), np.uint8), self.state["weights"].shape)
        self.state["weights"] += self.state["rate"] * (steps / 128 - 1)
        return {"mean": self.state["weights"].mean()}

    def end(self, trainer):  # what must be the same with and without a pause
        result = trainer.run()
        return result.looks, result.policy.weights.tolist(), {**self.state, "weights": self.state["weights"].tolist()}


@pytest.mark.parametrize("stops, shown", [((3,), [2, 3, 4, 5]), (("the call",), [2, 3, 4, 5]), ((6, 9), [5]), ((5, 8), [4, 5])])
def test_an_interrupted_run_ends_like_one_without_a_pause(tmp_path, monkeypatch, stops, shown):
    now, looks = [5.0], []
    monkeypatch.setattr(module, "time", SimpleNamespace(perf_counter=lambda: now[0]))

    def run(start, *where, stop_at=None, **settings):
        def works(place):
            now[0] += 10 * (place != "the call")  # seconds, also for an update whose work is lost
            if place == stop_at:
                raise KeyboardInterrupt

        def on_evaluate(look):
            looks.append(look.number)
            learner.state["rate"] /= 1 + (look.number == 1)
            if look.number == 2:
                learner.state["weights"] *= -1
                works("the call")
        looks.clear()
        learner = Walker(works)
        trainer = start(*where, learner=learner, on_evaluate=on_evaluate, **settings)
        now[0] += 1_000  # a pause
        if not stop_at:
            return learner.end(trainer), [look.seconds for look in trainer.looks]
        with pytest.raises(KeyboardInterrupt):
            trainer.run()

    kuhn = {"game_id": "kuhn", "stop": TimeLimit(seconds=95), **SETTINGS}
    whole = run(Trainer, **kuhn)
    run(Trainer, checkpoint_dir=tmp_path, stop_at=stops[0], **kuhn)
    for stop_at in stops[1:]:
        run(Trainer.resume, tmp_path, stop_at=stop_at)
    assert run(Trainer.resume, tmp_path) == whole and whole[1] == [0, 20, 40, 60, 80, 100] and looks == shown
