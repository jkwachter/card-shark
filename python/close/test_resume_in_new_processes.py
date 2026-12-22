"""Every checkpoint of a run, resumed in a process of its own. python/tests resumes in one process only, because
each new one takes a second or more."""

import hashlib
import importlib.util
import shutil
import subprocess
import sys
from pathlib import Path

import pytest

SHORT = importlib.util.spec_from_file_location("checkpoint", Path(__file__).resolve().parents[1] / "tests/test_checkpoint.py")
own = importlib.util.module_from_spec(SHORT)
SHORT.loader.exec_module(own)
Full, HIDDEN = own.Full, {}


class Elsewhere(own.Forgets):
    """Hides its momentum in its module, where only a new process misses it."""

    def on_start(self, context):
        super().on_start(context)
        self.slots = HIDDEN.setdefault("slots", self.slots)


def digest(end):
    return hashlib.sha256(repr(end).encode()).hexdigest()


def in_new_processes(kind, folders, updates):
    """The digest of the end of each run, resumed with a learner of this kind. They run at the same time."""
    code = ("import sys, importlib.util as u; s = u.spec_from_file_location('own', sys.argv[1]); m = u.module_from_spec(s); "
            "s.loader.exec_module(m); learner, rule = getattr(m, sys.argv[2])(), m.own.StepLimit(m.own.STEPS * int(sys.argv[4])); "
            "print(m.digest(m.own.ends(m.own.Trainer.resume(sys.argv[3], learner, stop=rule), learner)))")
    started = [subprocess.Popen([sys.executable, "-c", code, __file__, kind, str(folder), str(updates)],
                                stdout=subprocess.PIPE, text=True) for folder in folders]
    return [one.communicate()[0].strip() for one in started]


@pytest.mark.parametrize("game", [own.KUHN, own.KUHN3, own.LEDUC], ids=["kuhn", "kuhn3", "leduc"])
def test_a_run_goes_on_in_a_new_process_after_every_update(tmp_path, game):
    learner, looks = Full(), 8
    run = own.train(learner, tmp_path / "run", game, looks)
    # The save of a look comes after this call, so it finds the one of the look before.
    run._on_evaluate = lambda look: look.number and shutil.copytree(tmp_path / "run", tmp_path / str(look.number - 1))
    whole = own.ends(run, learner)
    found = in_new_processes("Full", [tmp_path / str(number) for number in range(looks)], looks)
    assert found == [digest(own.later(whole, number)) for number in range(looks)]


def test_state_that_a_learner_hides_in_its_module_is_missed_in_a_new_process(tmp_path):
    learner, resumed = Elsewhere(), Elsewhere()
    end = own.ends(own.train(learner, None), learner)
    HIDDEN.clear()
    own.train(Elsewhere(), tmp_path / "run", looks=2).run()
    shutil.copytree(tmp_path / "run", tmp_path / "copy")
    here = own.Trainer.resume(tmp_path / "run", resumed, stop=own.StepLimit(own.STEPS * 4))
    assert own.ends(here, resumed) == own.later(end, 2)  # in the same process nothing shows
    found, = in_new_processes("Elsewhere", [tmp_path / "copy"], 4)
    assert len(found) == 64 and found != digest(own.later(end, 2))
