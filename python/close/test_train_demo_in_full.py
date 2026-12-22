"""The training demonstration as the user runs it. It takes 2 to 3 s, so python/tests runs it in short
and the rest waits for the close (python ci/check.py --close)."""

import importlib.util
from pathlib import Path

SHORT = Path(__file__).resolve().parents[1] / "tests" / "test_train_demo.py"


def test_the_demonstration_with_its_real_sizes(capsys):
    spec = importlib.util.spec_from_file_location("short_train_demo", SHORT)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    module.load().main()
    module.check(capsys.readouterr().out, 0.05, 600)
