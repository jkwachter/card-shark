"""Plants every fault that the measuring tool must notice. Run by ci/check.py."""

import contextlib
import io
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
from check import CLIPPY  # noqa: E402

QUIET = {"mains power": True, "power plan": "Balanced", "docker": "engine 1, 0 containers", "containers": [], "building": [], "slept": 0}
windows = unittest.skipUnless(os.name == "nt", "speed is measured on Windows only")


class Trust(unittest.TestCase):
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
        job = mock.Mock(processor=0, run=lambda _: (0, "a figure", False), clock=mock.Mock(side_effect=((float(n), 0.0, 0.0) for n in range(999))))
        with mock.patch.multiple(measure, ask=ask, state=state, describe=mock.Mock(), calibrate=lambda: 1.0), \
                mock.patch.object(measure.time, "sleep"):
            result = measure.measure(["x"], job)
        self.assertLessEqual(since[0], asked[0] + 0.001)
        self.assertIn("slipped-in", result["void"][0])
        self.assertNotIn("output", result)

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
    def measured(self, code: str, late: bool = False, binding: bool = True, **changes) -> tuple[int, str]:
        """Exit code and report for a program that nothing disturbs, except for the changes."""
        run = measure.Job.run
        job = mock.Mock(processor=3, run=lambda command: run(mock.Mock(raise_all=lambda: late), command))
        calm = {"machine": mock.MagicMock(), "Job": lambda: job, "state": lambda: QUIET, "load_between": lambda *_: (0, 0), "calibrate": lambda: 1.0,
                "ask": lambda *_, **__: "", "busiest": lambda: "somebody"}
        code = f"print({measure.BINDING!r} if {binding} else ''); print(); {code}"
        with tempfile.TemporaryDirectory() as place, contextlib.redirect_stdout(io.StringIO()) as shown, contextlib.redirect_stderr(shown), \
                mock.patch.multiple(measure, FOLDER=Path(place), **{**calm, **changes}), \
                mock.patch.object(sys, "argv", ["measure.py", "--", sys.executable, "-c", code]), mock.patch.object(measure.time, "sleep"):
            result = measure.main()
            saved = "".join(file.read_text(encoding="utf-8") for file in Path(place).glob("measurements/*"))
        return result, shown.getvalue().split("Saved in")[0] + saved

    def test_a_disturbed_run_is_refused_or_void_and_shows_no_figure(self):
        battery = {**QUIET, "mains power": False}
        for expected, word, changes in (
            (3, "battery", {"state": lambda: battery}),
            (3, "5.0 processors", {"load_between": lambda *_: (5, 0)}),
            (3, "another program", {"wrong_program": lambda _: "another program"}),
            (4, "battery", {"state": mock.Mock(side_effect=[QUIET, battery])}),
            (4, "5.0 processors", {"load_between": mock.Mock(side_effect=[(0, 0), (5, 0)])}),
            (4, "speed by 10.0%", {"calibrate": mock.Mock(side_effect=[1.0, 1.1])}),
            (4, "without high priority", {"late": True, "STARTING": -1}),
        ):
            with self.subTest(word, expected=expected):
                code, report = self.measured("import time; time.sleep(0.2); print(f'bench: {2 * 617} ns/iter')", **changes)
                self.assertEqual(code, expected, report)
                self.assertIn(word, report)
                self.assertNotIn("1234", report)

    def test_only_what_cargo_builds_now_is_measured(self):
        def answer(code=0, fresh=True):
            lines = ['{"reason": "build-finished"}', json.dumps({"executable": "C:/new/leduc.exe", "fresh": fresh})]
            return mock.Mock(returncode=code, stdout="\n".join(lines), stderr="no such crate")

        for program, cargo, word in (("C:/new/leduc.exe", answer(), None), ("C:/old/leduc.exe", answer(), "Only what Cargo builds"),
                                     ("C:/new/leduc.exe", answer(fresh=False), "start once more"), ("C:/new/leduc.exe", answer(code=1), "no such crate")):
            with mock.patch.object(measure.subprocess, "run", return_value=cargo) as run:
                found = measure.wrong_program(Path(program))
            lint = run.call_args_list[0].args[0]
            self.assertEqual((lint[:2], lint[-len(CLIPPY):]), (["cargo", "clippy"], CLIPPY))
            self.assertIn(word, found) if word else self.assertIsNone(found)

    def test_what_the_benchmark_printed_is_kept(self):
        for figure in ("test a/b ... bench:     238,330 ns/iter (+/- 48,569)", "a/b   time:   [281.21 us 295.57 us 310.59 us]", "---- benchmark: 2 tests ----"):
            code, report = self.measured(f"print({figure!r})")
            self.assertEqual(code, 0, report)
            self.assertIn(f"\n\n{figure}\n\n", report)
            self.assertIn(f'{figure}\\n"', report)

    def test_a_run_without_a_figure_or_with_a_missed_limit_is_red(self):
        for program, word in (("print('Testing a/b\\nSuccess')", "--bench"), ("print('---- benchmark: 1 tests ----'); exit(1)", "code 1"),
                              ("print('bench: 5 ns/iter')", "nobody checked")):
            code, report = self.measured(program, binding=word != "nobody checked")
            self.assertEqual(code, 1)
            self.assertIn(word, report)

    def test_no_result_names_the_user_or_the_computer(self):
        _, report = self.measured("import os, platform; print('bench: 5 ns/iter', os.path.expanduser('~'), platform.node())")
        self.assertIn("bench: 5 ns/iter ~ COMPUTER", report)
        for name in (str(Path.home()), Path.home().as_posix(), platform.node()):
            self.assertNotIn(name.lower(), report.lower().replace("\\\\", "\\"))

    def test_a_child_of_a_child_gets_high_priority_too(self):
        # Python in an environment is one. In a program of its own, because the job would hold this one.
        last = ("import ctypes, time; mine = lambda: ctypes.windll.kernel32.GetPriorityClass(ctypes.c_void_p(-1)); end = time.monotonic() + 30\n"
                f"while mine() != {subprocess.HIGH_PRIORITY_CLASS} and time.monotonic() < end: time.sleep(0.05)\nprint('class', mine())")
        middle = f"import subprocess, sys; subprocess.run([sys.executable, '-c', {last!r}])"
        code = f"import sys; sys.path.insert(0, {str(CI)!r}); sys.dont_write_bytecode = True; import measure; print(measure.Job().run([sys.executable, '-c', {middle!r}]))"
        self.assertIn(f"class {subprocess.HIGH_PRIORITY_CLASS}", measure.ask(sys.executable, "-c", code) or "failed")

    def test_cargo_is_refused(self):
        with mock.patch.object(sys, "argv", ["measure.py", "--", "cargo", "bench"]), mock.patch.object(measure.shutil, "which", return_value="cargo.exe"), \
                contextlib.redirect_stderr(io.StringIO()) as shown, self.assertRaises(SystemExit):
            measure.main()
        self.assertIn("--no-run", shown.getvalue())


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
