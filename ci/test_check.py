"""Breaks each time limit of ci/check.py once, and runs both halves at once. Run by ci/check.py."""

import contextlib
import io
import os
import subprocess
import sys
import time
import unittest
import unittest.mock
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
sys.dont_write_bytecode = True
import check  # noqa: E402
import container  # noqa: E402
from python_tests import too_slow  # noqa: E402


def program(crate: str, seconds: float, name: str = "all", passed: int = 2) -> str:
    """What cargo prints for one test program, on Windows."""
    return (f"     Running tests\\{name}\\main.rs (target\\debug\\build\\{crate}\\1a2b\\out\\{name}-1a2b.exe)\n\nrunning {passed} tests\n"
            f"test result: ok. {passed} passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in {seconds:.2f}s\n\n")


BOTH = program("cardshark-core", 1.25) + program("cardshark-games", 5.0)
LIMITS = {"cardshark-core": 2.0, "cardshark-games": 6.0}


class Limits(unittest.TestCase):
    def test_two_programs_of_one_name_belong_to_their_crates(self):
        output = "   Compiling x\n    Finished `test` profile in 9.00s\n" + BOTH + program("cardshark-core", 0.5, "cards")
        self.assertEqual(check.ran(output), {"cardshark-core": (4, 1.75), "cardshark-games": (2, 5.0)})
        linux = "     Running unittests src/lib.rs (/target/release/build/cardshark-core/1a2b/out/cardshark_core-1a2b)\n" + BOTH.split("\n", 1)[1]
        self.assertEqual(check.ran(linux)["cardshark-core"], (2, 1.25))

    def test_doc_tests_do_not_count(self):
        doc = "   Doc-tests cardshark_core\n" + program("cardshark-core", 3.9).split("\n", 1)[1]
        self.assertEqual(check.ran(BOTH + doc), check.ran(BOTH))

    def test_a_slow_crate_is_named_and_no_other(self):
        self.assertIsNone(check.broken_limit(BOTH, LIMITS))
        self.assertIn("cardshark-core ran 2.5 s; the check allows 2 s", check.broken_limit(BOTH + program("cardshark-core", 1.25, "cards"), LIMITS))
        self.assertIn("run the check once more while nothing else builds", check.broken_limit(BOTH + program("cardshark-core", 1.25, "cards"), LIMITS))
        self.assertIn("cardshark-games ran 7.0 s", check.broken_limit(BOTH.replace("5.00s", "7.00s"), LIMITS))

    def test_a_program_that_escapes_the_limits_fails(self):
        for escaped in (program("somebody-else", 0.1), program("cardshark-core", 0.1).replace("\\build\\cardshark-core\\1a2b\\out", "\\deps")):
            self.assertIn("no time limit holds for target", check.broken_limit(BOTH + escaped, LIMITS))
        self.assertIn("no test of cardshark-games ran", check.broken_limit(program("cardshark-core", 1.25) + program("cardshark-games", 0, passed=0), LIMITS))
        again = program("cardshark-core", 0.01).split("\n", 1)[1]  # a program that starts itself again prints a second result
        for text in (BOTH.replace("; finished in 1.25s", ""), again.join(BOTH.split("\n", 1)), BOTH.replace("1.25s\n\n", "1.25s\n\nno line end")):
            self.assertIn("gives not exactly one time", check.broken_limit(text, LIMITS))

    def test_the_second_run_of_a_path_chooses_the_same_packages(self):
        for name, command in check.STEPS:
            if name in check.TEST_SECONDS:
                self.assertEqual(check.again(command, "tree::"), [*command, "--tests", "--", "tree::"])
                self.assertNotIn("-p", command)

    def test_the_check_asks_the_guard(self):
        must = "".join(f"test {test} ... ok\n" for test in check.MUST_RUN["tests, debug"])
        good, tree = must + BOTH + program("cardshark-algos", 1), program("cardshark-games", 0.1)
        for first, code, second, code_2, wanted in (
                (good, 0, tree, 0, 0), (good, 1, tree, 0, 1), (good, 0, tree, 1, 1), (good[len(must):], 0, tree, 0, 1),
                (good.replace("1.25s", "7.00s"), 0, tree, 0, 1), (good.replace("1.00s", "7.00s"), 0, tree, 0, 1), (good, 0, tree.replace("0.10s", "7.00s"), 0, 1)):
            answers = [subprocess.CompletedProcess([], code, first), subprocess.CompletedProcess([], code_2, second)]
            with (unittest.mock.patch.multiple(check, STEPS=[step for step in check.STEPS if step[0] == "tests, debug"], wrong_rust=lambda: None),
                  unittest.mock.patch.object(subprocess, "run", side_effect=answers), unittest.mock.patch.dict(os.environ), contextlib.redirect_stdout(io.StringIO())):
                self.assertEqual(check.check_here("a test"), wanted)

    def test_a_slow_python_test_is_named(self):
        output = "== slowest durations ==\n2.31s call     python/tests/test_a.py::test_b[x y]\n0.50s call     python/tests/test_a.py::test_c\n"
        self.assertEqual(too_slow(output, 2.0), ["python/tests/test_a.py::test_b[x y] 2.31 s"])
        self.assertEqual(too_slow("1 passed in 0.10s\n", 2.0), [])

    def test_setup_call_and_teardown_count_together(self):
        output = "1.50s setup    python/tests/a.py::slow\n1.50s call     python/tests/a.py::slow\n0.05s teardown python/tests/a.py::slow\n"
        self.assertEqual(too_slow(output, 2.0), ["python/tests/a.py::slow 3.05 s"])


class Image(unittest.TestCase):
    def test_only_a_missing_image_is_built(self):
        for code, error, wanted in ((0, "", ["image", "run"]), (1, "Error response from daemon: No such image: cardshark-build:1", ["image", "version", "build", "run"]),
                                    (1, "context deadline exceeded", ["image", "version"])):
            asked = []

            def answer(words, **_):
                asked.append(words[1])
                return subprocess.CompletedProcess(words, code if words[1] == "image" else 0, "", error)

            with (unittest.mock.patch.object(container.subprocess, "run", answer), unittest.mock.patch.object(container.shutil, "which", lambda _: "docker"),
                  contextlib.redirect_stderr(io.StringIO()) as told):
                result = container.run(["true"], [])
            self.assertEqual((asked, result), (wanted, 0 if "run" in wanted else 1))
            self.assertEqual("deadline" in told.getvalue(), "run" not in wanted)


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

    def test_a_failure_keeps_its_text_in_a_pipe_of_windows(self):
        code = ("import sys; sys.path.insert(0, 'ci'); import check; real = check.at_once; sys.argv = ['check.py', '--both']; "
                "fails = [sys.executable, '-c', 'import sys; sys.stdout.buffer.write((chr(0x2501) * 40).encode()); sys.exit(1)']; "
                "check.at_once = lambda halves, here: real([fails], lambda: 0); sys.exit(check.main())")
        environment = {name: value for name, value in os.environ.items() if name != "PYTHONUTF8"} | {"PYTHONIOENCODING": "cp1252"}
        done = subprocess.run([sys.executable, "-c", code], cwd=check.ROOT, env=environment, capture_output=True)
        self.assertTrue(done.stdout.decode().replace("\r", "").endswith("\u2501" * 40 + "\nFAILED in the container; the lines above say where.\n"), done)
        self.assertEqual(done.returncode, 1)

    def test_the_container_half_runs_its_commands_in_turn(self):
        say = [[sys.executable, "-c", f"print('{word}')"] for word in ("first", "second")]
        with contextlib.redirect_stdout(io.StringIO()) as out:
            self.assertEqual(check.at_once(say, lambda: print("here") or 0), 0)
        self.assertTrue(out.getvalue().endswith("first\nsecond\nhere\n"), out.getvalue())


if __name__ == "__main__":
    unittest.main()
