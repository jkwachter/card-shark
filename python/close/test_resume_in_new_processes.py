"""Every checkpoint of a run, resumed in a process of its own. python/tests does it in one process, and twice in a new one."""

import importlib.util
import shutil
from pathlib import Path

import pytest

SHORT = importlib.util.spec_from_file_location("checkpoint", Path(__file__).resolve().parents[1] / "tests/test_checkpoint.py")
own = importlib.util.module_from_spec(SHORT)
SHORT.loader.exec_module(own)


@pytest.mark.parametrize("game", [own.KUHN, own.KUHN3, own.LEDUC], ids=["kuhn", "kuhn3", "leduc"])
def test_a_run_goes_on_in_a_new_process_after_every_update(tmp_path, game):
    learner, looks = own.Full(), 8
    run = own.train(learner, tmp_path / "run", game, looks)
    # The save of a look comes after this call, so it finds the one of the look before.
    run._on_evaluate = lambda look: look.number and shutil.copytree(tmp_path / "run", tmp_path / str(look.number - 1))
    whole = own.ends(run, learner)
    found = own.in_new_processes([("Full", tmp_path / str(number), looks) for number in range(looks)])
    assert found == [own.digest(own.later(whole, number)) for number in range(looks)]
