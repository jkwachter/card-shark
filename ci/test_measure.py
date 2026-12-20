"""Plants every fault that the measuring tool must notice. Run by ci/check.py."""

import json
import os
import platform
import subprocess
import sys
import tempfile
import threading
import time
import unittest
from pathlib import Path
from unittest import mock

CI = Path(__file__).resolve().parent
sys.path.insert(0, str(CI))
sys.dont_write_bytecode = True
import machine_lock  # noqa: E402
import measure  # noqa: E402

QUIET = {"mains power": True, "power plan": "Balanced", "docker": "engine 1, 0 containers", "containers": [], "building": [], "slept": 0}
windows = unittest.skipUnless(os.name == "nt", "speed is measured on Windows only")


class Verdicts(unittest.TestCase):
    def test_limits(self):
        for value, speed, expected in ((104, 100, "met"), (102, 100, "undecided"), (97, 94, "undecided"), (92, 100, "undecided"),
                                       (89, 100, "missed"), (89, 80, "undecided"), (79, 80, "missed"), (50, None, "undecided")):
            self.assertEqual(measure.judge(value, 100, 2.0, True, speed), expected, (value, speed))
            self.assertEqual(measure.judge(10_000 / value, 100, 2.0, False, speed), expected, ("time", value, speed))
        self.assertEqual(measure.judge(85, 100, 20.0, True, 100), "undecided")

    def test_a_busy_computer_is_not_a_missed_limit(self):
        for value, margin in ((580.1, 2.6), (582.7, 1.9)):  # this happened: the same program reaches 625 when all is quiet
            self.assertEqual(measure.judge(value, 600, margin, True, 94), "undecided")

    def test_scatter_counts_even_if_two_medians_agree(self):
        self.assertEqual(measure.by_chance([5.0] * 20), 0)
        self.assertGreater(measure.by_chance([90.0, 110.0] * 10), 10)

    def test_the_best_speed_is_remembered_apart_from_the_results(self):
        with tempfile.TemporaryDirectory() as place:
            file = Path(place) / "best.json"
            self.assertIsNone(measure.best_before([1.0, 1.1], file))
            self.assertEqual(measure.best_before([2.0], file)["seconds"], 1.0)
            self.assertEqual(measure.best_before([0.9], file)["seconds"], 1.0)  # never its own
            self.assertEqual(measure.best_before([2.0], file)["seconds"], 0.9)
            file.write_text("{")
            self.assertIsNone(measure.best_before([2.0], file))

    def test_the_watch_begins_before_the_first_question_to_docker(self):
        asked = []

        def ask(*command, **_):
            since.append(float(command[command.index("--since") + 1]))
            return "slipped-in"

        def state():
            asked.append(time.time())
            threading.Event().wait(0.05)  # a question takes time; a watch that begins after it is late
            return QUIET

        since = []
        job = mock.Mock(processor=0, clock=mock.Mock(side_effect=((float(n), 0.0, 0.0) for n in range(999))))
        with mock.patch.multiple(measure, ask=ask, state=state, describe=mock.Mock(), run=lambda *_: 1.0, calibrate=lambda: 1.0), \
                mock.patch.object(measure.time, "sleep"):
            result = measure.measure({"build": ["x"]}, None, job)
        self.assertLessEqual(since[0], asked[0] + 0.001)
        self.assertIn("slipped-in", result["void"][0])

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

    def test_a_run_that_is_too_short_gives_no_figure(self):
        # The clock is a fake, because on a busy computer even an empty program can take long.
        def run(seconds):
            with mock.patch.object(measure.time, "perf_counter", side_effect=[0.0, seconds]):
                return measure.run(["cmd", "/c", "exit 0"], None)

        self.assertEqual(run(measure.SHORTEST), measure.SHORTEST)
        with self.assertRaisesRegex(measure.Failed, "One run took"):
            run(measure.SHORTEST * 0.99)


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
        until = time.monotonic() + 30  # Windows ends it a little later; left alone, it would run for 60 s
        while child in (measure.ask("tasklist", "/fi", f"pid eq {child}") or child) and time.monotonic() < until:
            time.sleep(0.1)
        self.assertLess(time.monotonic(), until, "the measured program outlived its owner")


if __name__ == "__main__":
    unittest.main()
