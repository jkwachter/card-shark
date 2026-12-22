"""A run whose process is killed again and again ends like one left alone. For the close: it starts 14 processes."""

import random
import sys
import time
from pathlib import Path
from subprocess import PIPE, Popen

RUN = f"""
import sys
from pathlib import Path
sys.path.insert(0, {str(Path(__file__).parents[1] / "tests")!r})
from cardshark import StepLimit
from test_resume import SETTINGS, Trainer, Walker, np
def show(look):
    learner.state["heavy"] = np.arange(4e6)  # 32 MB, so that writing takes long enough to be hit
    print("look", flush=True)
folder, learner = Path(sys.argv[1]), Walker()
print(learner.end(Trainer.resume(folder, learner, on_evaluate=show) if (folder / "checkpoint.npz").exists() else
      Trainer(learner, "leduc", stop=StepLimit(50 * 32), checkpoint_dir=folder, on_evaluate=show, **SETTINGS))[1:])
"""


def test_a_run_killed_at_random_moments_ends_like_one_left_alone(tmp_path):
    def start(folder): return Popen([sys.executable, "-c", RUN, str(tmp_path / folder)], stdout=PIPE, text=True)
    moments = random.Random(3)
    for _ in range(12):
        process = start("killed")
        for _ in range(moments.randint(1, 2)):
            assert process.stdout.readline() == "look\n"
        time.sleep(moments.random() / 20)  # the run saves just after it shows a look
        process.kill()
        assert process.communicate() and process.returncode, "the run was over before the kill"
    alone, killed = (start(folder).communicate(timeout=60)[0].split("look\n") for folder in ("alone", "killed"))
    assert len(killed) < len(alone) and killed[-1] == alone[-1] and "number" in alone[-1]
