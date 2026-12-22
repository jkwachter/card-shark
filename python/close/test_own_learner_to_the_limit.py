"""The run that we show a user, up to its limit of 0.05. It takes 1 to 2 s, so python/tests stops at 0.1
and the rest waits for the close (python ci/check.py --close)."""

import importlib.util
from pathlib import Path

SHORT = Path(__file__).resolve().parents[1] / "tests" / "test_own_learner.py"


def test_a_run_ends_by_itself_at_an_exploitability_of_5_hundredths():
    spec = importlib.util.spec_from_file_location("own_learner", SHORT)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    module.test_a_run_ends_by_itself_once_its_policy_is_good_enough(0.05)
