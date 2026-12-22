"""Breaks each time limit of ci/check.py once, and runs both halves at once. Run by ci/check.py."""

import contextlib
import io
import sys
import time
import unittest
import unittest.mock
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
sys.dont_write_bytecode = True
import check  # noqa: E402
from python_tests import too_slow  # noqa: E402

TESTS = ["cargo", "test", "--workspace", "--exclude", "cardshark-py", "--locked", "--no-fail-fast", "--release"]
CARGO = "running 2 tests\ntest result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 1.25s\n"


class Limits(unittest.TestCase):
    def test_a_crate_with_a_limit_runs_apart(self):
        with unittest.mock.patch.dict(check.SECONDS, {"cardshark-core": {"tests, release": 2.0}}, clear=True), unittest.mock.patch.dict(check.PATHS, clear=True):
            (first, none, _), (alone, limit, counted) = check.parts("tests, release", TESTS)
        self.assertEqual((none, limit, counted), (None, ("cardshark-core", 2.0), True))
        self.assertEqual(first, TESTS[:5] + ["--exclude", "cardshark-core"] + TESTS[5:])
        self.assertEqual(alone, ["cargo", "test", "-p", "cardshark-core", *TESTS[5:]])

    def test_without_the_crate_nothing_changes(self):
        with unittest.mock.patch.dict(check.SECONDS, {"cardshark-gone": {"tests, release": 2.0}}, clear=True), unittest.mock.patch.dict(check.PATHS, {"cardshark-gone": "tree::"}, clear=True):
            self.assertEqual(check.parts("tests, release", TESTS), [(TESTS, None, True)])

    def test_a_path_with_a_limit_runs_again_alone_and_does_not_count_twice(self):
        with unittest.mock.patch.dict(check.SECONDS, clear=True), unittest.mock.patch.dict(check.PATHS, {"cardshark-games": "tree::"}, clear=True):
            (first, *_), (alone, limit, counted) = check.parts("tests, debug", TESTS[:-1])
            self.assertEqual(check.parts("lint", ["cargo", "clippy", "--locked"]), [(["cargo", "clippy", "--locked"], None, True)])
        self.assertEqual(first, TESTS[:-1])
        self.assertEqual(alone, ["cargo", "test", "-p", "cardshark-games", "--tests", *TESTS[5:-1], "--", "tree::"])
        self.assertEqual((limit, counted), (("cardshark-games, tree::", 6.0), False))

    def test_only_running_counts(self):
        self.assertEqual(check.seconds_run(CARGO * 2 + "   Compiling x\n    Finished `test` profile in 9.00s\n"), 2.5)

    def test_doc_tests_do_not_count(self):
        output = "     Running unittests src/lib.rs (x)\n" + CARGO + "   Doc-tests cardshark_core\n" + CARGO.replace("1.25", "3.90")
        self.assertEqual(check.seconds_run(output), 1.25)
        self.assertEqual(check.seconds_run(output + "     Running tests/all/main.rs (y)\n" + CARGO), 2.5)

    def test_a_slow_python_test_is_named(self):
        output = "== slowest durations ==\n2.31s call     python/tests/test_a.py::test_b[x y]\n0.50s call     python/tests/test_a.py::test_c\n"
        self.assertEqual(too_slow(output, 2.0), ["python/tests/test_a.py::test_b[x y] 2.31 s"])
        self.assertEqual(too_slow("1 passed in 0.10s\n", 2.0), [])

    def test_setup_call_and_teardown_count_together(self):
        output = "1.50s setup    python/tests/a.py::slow\n1.50s call     python/tests/a.py::slow\n0.05s teardown python/tests/a.py::slow\n"
        self.assertEqual(too_slow(output, 2.0), ["python/tests/a.py::slow 3.05 s"])


class AtOnce(unittest.TestCase):
    def test_both_halves_run_together_and_print_in_order(self):
        away = [sys.executable, "-c", "import time; time.sleep(1); print('container'); raise SystemExit(1)"]
        start, out = time.perf_counter(), io.StringIO()
        with contextlib.redirect_stdout(out):
            result = check.at_once([away, [sys.executable, "-c", "print('never')"]], lambda: time.sleep(1) or print("here") or 0)
        self.assertLess(time.perf_counter() - start, 1.8)
        self.assertTrue(out.getvalue().endswith("container\nhere\n\nFAILED in the container; the lines above say where.\n"), out.getvalue())
        self.assertNotIn("never", out.getvalue())  # the container half stops at its first failure
        self.assertEqual(result, 1)  # either half failing fails the whole

    def test_the_last_line_names_each_half_that_failed(self):
        with contextlib.redirect_stdout(io.StringIO()) as out:
            self.assertEqual(check.at_once([[sys.executable, "-c", "print('PASSED')"]], lambda: print("PASSED here") or 1), 1)
        self.assertTrue(out.getvalue().endswith("PASSED here\n\nFAILED in this computer; the lines above say where.\n"), out.getvalue())

    def test_the_container_half_runs_its_commands_in_turn(self):
        say = [[sys.executable, "-c", f"print('{word}')"] for word in ("first", "second")]
        with contextlib.redirect_stdout(io.StringIO()) as out:
            self.assertEqual(check.at_once(say, lambda: print("here") or 0), 0)
        self.assertTrue(out.getvalue().endswith("first\nsecond\nhere\n"), out.getvalue())


if __name__ == "__main__":
    unittest.main()
