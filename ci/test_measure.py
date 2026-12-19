"""Plants every fault that the measuring tool must notice. Run by ci/check.py."""

import json
import os
import platform
import subprocess
import sys
import tempfile
import time
import unittest
from pathlib import Path

CI = Path(__file__).resolve().parent
sys.path.insert(0, str(CI))
sys.dont_write_bytecode = True
import machine_lock  # noqa: E402
import measure  # noqa: E402

QUIET = {"mains power": True, "power plan": "Balanced", "docker": "engine 1, 0 containers", "containers": [], "building": [], "slept": 0}
windows = unittest.skipUnless(os.name == "nt", "speed is measured on Windows only")


class Verdicts(unittest.TestCase):
    def test_a_limit_inside_the_margin_is_undecided(self):
        for value, at_least, expected in ((110, True, "met"), (90, True, "missed"), (101, True, "undecided"), (99, True, "undecided"),
                                          (110, False, "missed"), (90, False, "met"), (99, False, "undecided")):
            self.assertEqual(measure.judge(value, 100, 2.0, at_least), expected, (value, at_least))

    def test_scatter_counts_even_if_two_medians_agree(self):
        self.assertEqual(measure.by_chance([5.0] * 20), 0)
        self.assertGreater(measure.by_chance([90.0, 110.0] * 10), 10)

    def test_a_slow_day_is_noticed(self):
        with tempfile.TemporaryDirectory() as place:
            folder = Path(place)
            self.assertEqual(measure.against_best([2.0, 2.0, 2.0], folder), 100)
            (folder / "broken.json").write_text("{")
            (folder / "a.json").write_text(json.dumps({"python": platform.python_version(), "conditions": {"calibration s": [1.0, 1.1]}}))
            self.assertEqual(measure.against_best([2.0, 2.0, 2.0], folder), 50)

    def test_quiet_is_neither_refused_nor_void(self):
        self.assertEqual(measure.obstacles(QUIET), [])
        self.assertEqual(measure.why_void(QUIET, QUIET, "", [1.0, 1.02], (0.5, 0.1)), [])

    def test_each_disturbance_is_named(self):
        for change, word in (({"mains power": False}, "battery"), ({"containers": ["database"]}, "database"), ({"building": ["rustc.exe"]}, "rustc.exe")):
            self.assertIn(word, " ".join(measure.obstacles({**QUIET, **change})))
            self.assertIn(word, " ".join(measure.why_void(QUIET, {**QUIET, **change}, "", [1.0, 1.0], (0, 0))))
        for found, word in ((measure.why_void(QUIET, {**QUIET, "power plan": "Saver"}, "", [1.0, 1.0], (0, 0)), "Saver"),
                            (measure.why_void(QUIET, QUIET, "short-lived", [1.0, 1.0], (0, 0)), "short-lived"),
                            (measure.why_void(QUIET, {**QUIET, "slept": 60}, "", [1.0, 1.0], (0, 0)), "slept"),
                            (measure.why_void(QUIET, QUIET, None, [1.0, 1.0], (0, 0)), "nobody knows"),
                            (measure.why_void(QUIET, QUIET, "", [1.0, 1.0, 1.04], (0, 0)), "4.0%"),
                            (measure.why_void(QUIET, QUIET, "", [1.0, 0.96, 1.0], (0, 0)), "4.2%"),
                            (measure.why_void(QUIET, QUIET, "", [1.0, 1.0], (3.5, 0)), "3.5 processors"),
                            (measure.why_void(QUIET, QUIET, "", [1.0, 1.0], (1, 0.8)), "80%")):
            self.assertEqual(len(found), 1, found)
            self.assertIn(word, found[0])


@windows
class Programs(unittest.TestCase):
    def python(self, code: str, metric: str | None = None) -> float:
        return measure.run([sys.executable, "-c", "import time; time.sleep(0.25);" + code], metric)

    def test_the_number_of_the_program_is_used(self):
        self.assertEqual(self.python("print('sum: 3'); print('steps/s: 1200.5')", "steps/s"), 1200.5)
        self.assertGreater(self.python(""), 0.25)

    def test_no_figure_from_a_program_that_failed(self):
        for code, metric in (("exit(3)", None), ("print('steps/s: 5'); exit(1)", "steps/s"), ("", "steps/s"), ("print('steps/s: 1,200')", "steps/s"),
                             ("print('steps/s: nan')", "steps/s"), ("print('steps/s: 1\\nsteps/s: 2')", "steps/s")):
            with self.assertRaises(measure.Failed, msg=code):
                self.python(code, metric)
        with self.assertRaises(measure.Failed):
            measure.run(["cmd", "/c", "exit 0"], None)  # too short


@windows
class Lock(unittest.TestCase):
    def setUp(self):
        place = tempfile.TemporaryDirectory()
        self.addCleanup(place.cleanup)
        self.folder, machine_lock.FOLDER = machine_lock.FOLDER, Path(place.name)
        self.addCleanup(setattr, machine_lock, "FOLDER", self.folder)
        held = os.environ.pop(machine_lock.HELD, None)  # ci/check.py runs this under the real lock
        if held:
            self.addCleanup(os.environ.__setitem__, machine_lock.HELD, held)

    def other(self, what: str, alone: bool, body: str = "print('in', flush=True); time.sleep(60)") -> subprocess.Popen:
        """Another program that takes the lock. It prints "in" once it has it."""
        code = (f"import sys, time; sys.path.insert(0, {str(CI)!r}); sys.dont_write_bytecode = True\nimport machine_lock, pathlib\n"
                f"machine_lock.FOLDER = pathlib.Path({str(machine_lock.FOLDER)!r})\n"
                f"with machine_lock.machine({what!r}, alone={alone}): {body}")
        process = subprocess.Popen([sys.executable, "-c", code], stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
        self.addCleanup(lambda: (process.kill(), process.communicate()))
        return process

    def free(self, alone: bool, patience: float = 0.3) -> bool:
        try:
            with machine_lock.machine("test", alone, patience):
                return True
        except machine_lock.Busy as reason:
            self.reason = str(reason)
            return False

    def test_builds_share_and_a_measurement_waits(self):
        build = self.other("build in A", alone=False)
        build.stdout.readline()
        self.assertTrue(self.free(alone=False))
        self.assertFalse(self.free(alone=True))
        self.assertIn("build in A", self.reason)

    def test_a_lock_is_kept_while_its_owner_lives_and_free_when_it_is_killed(self):
        owner = self.other("measuring A", alone=True)
        owner.stdout.readline()
        self.assertFalse(self.free(alone=False))
        self.assertFalse(self.free(alone=True, patience=1))
        owner.kill()
        owner.wait()
        self.assertTrue(self.free(alone=True, patience=5))
        self.assertEqual(machine_lock.holders(), [])

    def test_new_builds_queue_behind_a_waiting_measurement(self):
        build = self.other("build", alone=False)
        build.stdout.readline()
        waiting = self.other("measuring", alone=True)
        waiting.stderr.readline()  # "Waiting for ..."
        self.assertFalse(self.free(alone=False))
        build.kill()
        self.assertEqual(waiting.stdout.readline().strip(), "in")

    def test_no_measurement_inside_a_build(self):
        with machine_lock.machine("build"):
            self.assertTrue(self.free(alone=False))  # a check that starts another step
            self.assertFalse(self.free(alone=True))

    def test_the_measured_program_ends_with_its_owner(self):
        code = (f"import sys, subprocess; sys.path.insert(0, {str(CI)!r}); sys.dont_write_bytecode = True\nimport measure; job = measure.Job()\n"
                "child = subprocess.Popen([sys.executable, '-c', 'import time; time.sleep(60)'])\nprint(child.pid, flush=True); child.wait()")
        owner = subprocess.Popen([sys.executable, "-c", code], stdout=subprocess.PIPE, text=True)
        self.addCleanup(owner.stdout.close)
        child = owner.stdout.readline().strip()
        self.assertIn(child, measure.ask("tasklist", "/fi", f"pid eq {child}"))
        owner.kill()
        owner.wait()
        time.sleep(0.5)
        self.assertNotIn(child, measure.ask("tasklist", "/fi", f"pid eq {child}"))


if __name__ == "__main__":
    unittest.main()
