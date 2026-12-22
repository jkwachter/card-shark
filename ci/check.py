"""Is this change safe? Run before every review.

    python ci/check.py            in the official container
    python ci/check.py --native   on this computer, with the tools installed here
    python ci/check.py --both     in both places at once, as a review needs it; this
                                  computer runs in debug only the tests of the binding
    python ci/check.py --close    the long tests that wait for the close; with --native or
                                  --both, as above

It stops at the first failure and names the cause. While somebody measures speed
on this computer, it waits.
"""

import argparse
import contextlib
import io
import os
import platform
import re
import subprocess
import sys
import threading
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT / "ci"))
sys.dont_write_bytecode = True
from container import pinned_rust  # noqa: E402
from python_tests import BUSY  # noqa: E402

# Overflow checks do not see a cast that cuts a number short, so Clippy refuses it.
CASTS = ["cast_possible_truncation", "cast_sign_loss", "cast_possible_wrap"]
# An exception to a rule must say why.
CLIPPY = ["-D", "warnings", "-D", "clippy::allow_attributes_without_reason", *(word for lint in CASTS for word in ("-D", f"clippy::{lint}"))]
# ci/measure.py lints cardshark-bench before it measures. Here it would compile criterion in every check.
STEPS = [
    ("crate rules, self-test", [sys.executable, "ci/test_crate_rules.py"]),
    ("crate rules", None),
    ("measuring, self-test", [sys.executable, "ci/test_measure.py"]),
    ("check, self-test", [sys.executable, "ci/test_check.py"]),
    ("format", ["cargo", "fmt", "--all", "--check"]),
    ("lint", ["cargo", "clippy", "--workspace", "--exclude", "cardshark-bench", "--locked", "--all-targets", "--", *CLIPPY]),
    ("tests, debug", ["cargo", "test", "--workspace", "--exclude", "cardshark-py", "--locked", "--no-fail-fast"]),
    ("tests, release", ["cargo", "test", "--workspace", "--exclude", "cardshark-py", "--locked", "--no-fail-fast", "--release"]),
    ("Python tests", [sys.executable, "ci/python_tests.py", "--check"]),
]
# Marked for the close: `#[ignore = "why"]` in Rust, python/close in Python. Charter 03.
CLOSE = [
    ("tests for the close", ["cargo", "test", "--workspace", "--exclude", "cardshark-py", "--locked", "--no-fail-fast", "--release", "--", "--ignored"]),
    ("Python tests, close", [sys.executable, "ci/python_tests.py", "--all-pythons", "python/close"]),
]
# Charter 03: seconds that the tests of a crate may run in the check, compiling not counted.
# cardshark-core holds TreeHandle (task 5); its tests ran 1.7 to 1.9 s in debug and 0.95 s in release.
TEST_SECONDS = {"tests, debug": 6.0, "tests, release": 2.0}
SECONDS = {crate: TEST_SECONDS for crate in ("cardshark-core", "cardshark-algos")}
# Tests limited by path in a crate that has no limit: they run with the rest, and again alone under it.
# Both runs choose the same packages. With -p, Cargo picks other features for the shared crates and builds
# them and the tests again, which took a quarter of the check (68ed8a6, 2026-12-21).
# The tree of task 5 is tested in cardshark-games, whose tests ran 5.2 to 6.0 s in debug: too close to 6 s.
PATHS = {"cardshark-games": "tree::"}
# Charter 02: with --both, the computer runs in debug only the binding's tests, because
# the container has run all of them, and the release tests run in both places.
BINDING_ONLY = ["cargo", "test", "-p", "cardshark-batch", "--test", "engine", "--locked", "--no-fail-fast", "--", "binding::"]
# Tests that must have run and passed. The first show that a wrong number stops the build:
# without its checks a debug build would leave the second one out, and Cargo would not say
# so. The binding's tests are named, so that none can move away from BINDING_ONLY unseen.
MUST_RUN = {
    "tests, debug": ["safe_build::a_sum_that_does_not_fit_stops_every_build - should panic", "safe_build::debug_assertions_stop_the_debug_build - should panic"],
    "tests, release": ["safe_build::a_sum_that_does_not_fit_stops_every_build - should panic"],
    "tests, debug, binding only": ["binding::memory_is_counted_where_it_is", "binding::python_gets_what_the_engine_writes"],
}
HINTS = {
    "format": "Run: cargo fmt --all",
    "tests, release": "The debug tests passed, so the two builds behave differently.",
}


def wrong_rust() -> str | None:
    wanted = pinned_rust()
    try:
        done = subprocess.run(["rustc", "--version"], capture_output=True, text=True, cwd=ROOT)
        answer = done.stdout or done.stderr
    except FileNotFoundError:
        answer = "no Rust"
    if answer.split()[1:2] != [wanted]:
        return f"This needs Rust {wanted}, and here is {answer.strip() or 'no Rust'}. The container has the right one."
    return None


def first_complaint(output: str) -> str:
    """The first error of the compiler, or a warning if warnings alone stopped it."""
    for kind in ("error", "warning"):
        found = re.findall(rf"^{kind}(?:\[\w+\])?: (.+)\n +--> (\S+)", output, re.M)
        if found:
            more = f" (and {len(set(found)) - 1} more)" if len(set(found)) > 1 else ""
            return f"{found[0][0]}, {found[0][1]}{more}"
    other = re.search(r"^error: (.+)", output, re.M)
    return other.group(1) if other else "see the output above."


def failed(step: str, cause: str, output: str = "") -> int:
    if output:
        print(output.rstrip())
    print(f"\nFAILED at {step}: {cause}", flush=True)
    return 1


def again(command: list[str], path: str) -> list[str]:
    """The same tests, only those of one path. The packages stay as they are, so nothing is built again."""
    return [*command, "--tests", "--", path]


def ran(output: str) -> dict[str, tuple[int, float]]:
    """For each crate in this output of cargo: how many tests passed, and how many seconds its test programs ran.

    The folder of a program names its crate. Its own name does not: two crates have a program called `all`.
    A program that no crate claims, or that gives not exactly one
    time (it started itself again, or printed a result), stands under its path.
    Doc-tests are left out: rustdoc compiles each one inside its time, 0.8 s of the 1 s of
    cardshark-core in release, and up to 3 s when the container runs at the same time."""
    total: dict[str, tuple[int, float]] = {}
    _, *rest = re.split(r"^ +(?:Running .*? \((.+)\)|Doc-tests \S+)$", output, flags=re.M)
    for program, text in zip(rest[::2], rest[1::2]):
        if program is None:
            continue
        folder = re.match(r".*[\\/]build[\\/]([^\\/]+)[\\/]", program)
        results = re.findall(r"^test result: .*?(\d+) passed;.*; finished in ([\d.]+)s$", text, re.M)
        crate = folder[1] if folder and len(results) == 1 and (ROOT / "crates" / folder[1]).is_dir() else program
        passed, seconds = total.get(crate, (0, 0.0))
        total[crate] = (passed + sum(int(count) for count, _ in results), seconds + sum(float(took) for _, took in results))
    return total


def broken_limit(output: str, limits: dict[str, float]) -> str | None:
    """Which limit these test programs break, or None if they keep them all."""
    found = ran(output)
    if lost := [program for program in found if not (ROOT / "crates" / program).is_dir()]:
        return f"no time limit holds for {', '.join(lost)}: no crate claims it, or it gives not exactly one time. See ran() in ci/check.py."
    for crate, limit in limits.items():
        passed, seconds = found.get(crate, (0, 0.0))
        if not passed:
            return f"no test of {crate} ran. It moved: change SECONDS or PATHS in ci/check.py."
        if seconds > limit:
            return (f"the tests of {crate} ran {seconds:.1f} s; the check allows {limit:.0f} s. "
                    f'Mark long ones #[ignore = "why"]; python ci/check.py --close runs them. {BUSY}')
    return None


def check_here(place: str, all_debug: bool = True, close: bool = False) -> int:
    start = time.perf_counter()
    home = Path(os.environ.get("CARGO_HOME", Path.home() / ".cargo")) / "bin"
    # Cargo's own warnings, such as an unused dependency, count as errors too.
    os.environ.update(CARGO_BUILD_WARNINGS="deny", PYTHONDONTWRITEBYTECODE="1")
    os.environ["PATH"] += os.pathsep + str(home)
    if cause := wrong_rust():
        return failed("Rust version", cause)
    for name, command in CLOSE if close else STEPS:
        began = time.perf_counter()
        note = ""
        if name == "tests, debug" and not all_debug:
            name, command = "tests, debug, binding only", BINDING_ONLY
        if name == "Python tests, close" and not (ROOT / "python/close").is_dir():
            print(f"  --  {name:26} none yet", flush=True)
            continue
        if command is None:
            from crate_rules import problems

            if found := problems(ROOT):
                return failed(name, "\n  ".join(["", *found]))
        else:
            def run(words: list[str]) -> subprocess.CompletedProcess:
                return subprocess.run(words, cwd=ROOT, text=True, encoding="utf-8", errors="replace", stdout=subprocess.PIPE, stderr=subprocess.STDOUT)

            done = run(command)
            if done.returncode:
                tests = sorted(set(re.findall(r"^test (.+?) \.\.\. FAILED$", done.stdout, re.M)))
                if tests:
                    cause = ", ".join(tests) + (f". {HINTS[name]}" if name in HINTS else "")
                else:
                    badly_formatted = name == "format" and not re.search(r"^error", done.stdout, re.M)
                    cause = HINTS["format"] if badly_formatted else first_complaint(done.stdout)
                return failed(name, cause, done.stdout)
            if missing := [test for test in MUST_RUN.get(name, []) if f"test {test} ... ok" not in done.stdout]:
                return failed(name, f"{', '.join(missing)} did not run. The build lacks its checks, or the test moved: change MUST_RUN.")
            if name in TEST_SECONDS:
                if cause := broken_limit(done.stdout, {crate: limits[name] for crate, limits in SECONDS.items()}):
                    return failed(name, cause, done.stdout)
                for crate, path in PATHS.items():
                    alone = run(again(command, path))
                    cause = first_complaint(alone.stdout) if alone.returncode else broken_limit(alone.stdout, {crate: TEST_SECONDS[name]})
                    if cause:
                        return failed(f"{name}, {path}", cause, alone.stdout)
            if name.startswith("tests"):
                counts = [sum(map(int, re.findall(rf"(\d+) {word};", done.stdout))) for word in ("passed", "ignored")]
                note = f"  {counts[0]} passed, {counts[1]} ignored"
            elif name.startswith("Python tests"):
                note = "  " + "; ".join(re.findall(r"^Python .+", done.stdout, re.M))
        print(f"  ok  {name:26} {time.perf_counter() - began:6.1f} s{note}", flush=True)
    only = "" if all_debug or close else ", with debug tests of the binding only; the container ran all"
    pythons = "" if close else ". Python tests in 3.11 only; 3.15 runs in ci/wheel.py at the close"
    print(f"PASSED{' for the close' if close else ''} on {place} in {time.perf_counter() - start:.0f} s{only}{pythons}", flush=True)
    return 0


def capital_letters(files: list[str]) -> list[str]:
    """Rust files whose names Linux would not find.

    Windows ignores case, also inside the container: `mod cards;` finds Cards.rs
    there and nowhere else. Clippy already wants module names in lower case. Git
    is asked, because it holds the name that others will get.
    """
    return [file for file in files if file.endswith(".rs") and file != file.lower()]


LIMITS = "python/limits, 1 GB"


def limits() -> int:
    """The tests of python/limits in the container under a limit of memory, with a line like every step."""
    began = time.perf_counter()
    command = [sys.executable, "ci/container.py", "--memory", "1g", "python", "ci/python_tests.py", "--all-pythons", "python/limits"]
    done = subprocess.run(command, cwd=ROOT, text=True, encoding="utf-8", errors="replace", stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    if done.returncode:
        return failed(LIMITS, (re.findall(r"^error: .+", done.stdout, re.M) or [f"exit code {done.returncode}"])[-1], done.stdout)
    print(f"  ok  {LIMITS:26} {time.perf_counter() - began:6.1f} s  " + "; ".join(re.findall(r"^Python .+", done.stdout, re.M)), flush=True)
    return 0


def at_once(containers: list[list[str]], here) -> int:
    """Both halves at the same time, each printed whole when both have ended: the container first.
    The commands of the container half run one after the other, until one fails."""
    print("The container and this computer check at once; each result follows when both are done.", flush=True)
    heard: list[str] = []
    codes: list[int] = []

    def away() -> None:
        for command in containers:
            done = subprocess.run(command, cwd=ROOT, text=True, encoding="utf-8", errors="replace", stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
            heard.append(done.stdout)
            codes.append(done.returncode)
            if done.returncode:
                break

    listener = threading.Thread(target=away)
    listener.start()
    with contextlib.redirect_stdout(io.StringIO()) as kept:
        result = here()
    listener.join()
    print(*heard, kept.getvalue(), sep="", end="", flush=True)
    if lost := [half for half, code in (("the container", next(filter(None, codes), 0)), ("this computer", result)) if code]:
        print(f"\nFAILED in {' and in '.join(lost)}; the lines above say where.", flush=True)
    return 1 if lost else 0


def main() -> int:
    # Into a file or a pipe, Python on Windows writes cp1252, and stops at the first character that it lacks:
    # the bars of pip, for example. Then nobody learns what failed.
    sys.stdout.reconfigure(encoding="utf-8")
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    choice = parser.add_mutually_exclusive_group()
    choice.add_argument("--native", action="store_true", help="on this computer")
    choice.add_argument("--both", action="store_true", help="in the container and on this computer at once")
    choice.add_argument("--inside", action="store_true", help=argparse.SUPPRESS)
    parser.add_argument("--close", action="store_true", help="only the long tests that wait for the close")
    parser.add_argument("--limits", action="store_true", help=argparse.SUPPRESS)
    parser.add_argument("--one-after-other", action="store_true", help="with --both: the container first, as before (for timing)")
    asked = parser.parse_args()
    if asked.inside:
        return check_here("the container", close=asked.close)
    if asked.limits:
        return limits()

    def git(*words: str) -> str:
        return subprocess.run(["git", *words], cwd=ROOT, capture_output=True, text=True).stdout.strip()

    changes = len(git("status", "--porcelain").splitlines())
    print(f"Commit {git('rev-parse', '--short', 'HEAD')}" + (f" with {changes} uncommitted changes" if changes else ""), flush=True)
    if found := capital_letters(git("ls-files", "--cached", "--others", "--exclude-standard").splitlines()):
        return failed("file names", f"Linux tells upper from lower case. Use lower case in: {', '.join(found)}")
    from container import main as in_container
    from machine_lock import together

    inside = ["python", "ci/check.py", "--inside", *(["--close"] if asked.close else [])]
    # The close also runs the tests of python/limits, under a limit of memory; after the rest, when the engine is built.
    halves = [[sys.executable, "ci/container.py", *inside]] + ([[sys.executable, "ci/check.py", "--limits"]] if asked.close else [])
    here = lambda: together(f"check in {ROOT.name}", lambda: check_here(f"{platform.system()}, native", asked.native, asked.close))  # noqa: E731
    if asked.both and not asked.one_after_other:
        result = at_once(halves, here)
    else:
        result = 0 if asked.native else in_container(inside) or (asked.close and limits())
        if not result and (asked.native or asked.both):
            result = here()
    if not result and changes:
        print(f"Not in the commit: {changes} changed or new files. The result holds only with them.")
    return result


if __name__ == "__main__":
    sys.exit(main())
