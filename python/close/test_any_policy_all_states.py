"""Every information state of Leduc, met in play. The rarest take most of the time, so python/tests stops
at 833 of 936 and the rest waits for the close (python ci/check.py --close)."""

import importlib.util
from pathlib import Path

SHORT = Path(__file__).resolve().parents[1] / "tests" / "test_any_policy.py"


def test_each_row_of_leduc_belongs_to_the_state_that_the_environment_shows():
    spec = importlib.util.spec_from_file_location("any_policy", SHORT)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    module.test_each_row_belongs_to_the_state_that_the_environment_shows("leduc", None, 936)
