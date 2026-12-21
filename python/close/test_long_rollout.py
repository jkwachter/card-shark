"""A usual rollout, held whole, makes no warning. Moved from python/tests/test_held_arrays.py, which keeps
a shorter one: it took 1.1 to 4.3 s in the container under load, above the 2 s that the check allows
a test (BE-D05), so it waits for the close (python ci/check.py --close)."""

from cardshark._native import Tables


def test_a_long_rollout_is_kept_without_a_word():
    """128 steps at 4,096 tables have 423 MB. A warning would be an error here."""
    tables = Tables("leduc", {}, 4096, [7], "training", 0, 0)
    kept = [tables.step(tables.random_actions())]
    columns = list(kept[0])
    before = {name: kept[0][name].tobytes() for name in columns}
    kept += [tables.step(tables.random_actions()) for _ in range(127)]
    assert before == {name: kept[0][name].tobytes() for name in columns}
