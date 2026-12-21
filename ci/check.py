"""Is this change safe? Run before every review.

    python ci/check.py            in the official container
    python ci/check.py --native   on this computer, with the tools installed here
    python ci/check.py --both     one after the other, as a review needs it; the second
                                  runs in debug only the tests of the binding

It stops at the first failure and names the cause. While somebody measures speed
on this computer, it waits.
"""

import argparse
import os
import platform
import re
import subprocess
import sys
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT / "ci"))
sys.dont_write_bytecode = True
from container import pinned_rust  # noqa: E402

# Overflow checks do not see a cast that cuts a number short, so Clippy refuses it.
CASTS = ["cast_possible_truncation", "cast_sign_loss", "cast_possible_wrap"]
# An exception to a rule must say why.
CLIPPY = ["-D", "warnings", "-D", "clippy::allow_attributes_without_reason", *(word for lint in CASTS for word in ("-D", f"clippy::{lint}"))]
# ci/measure.py lints cardshark-bench before it measures. Here it would compile criterion in every check.
STEPS = [
    ("crate rules, self-test", [sys.executable, "ci/test_crate_rules.py"]),
    ("crate rules", None),
    ("measuring, self-test", [sys.executable, "ci/test_measure.py"]),
    ("format", ["cargo", "fmt", "--all", "--check"]),
    ("lint", ["cargo", "clippy", "--workspace", "--exclude", "cardshark-bench", "--locked", "--all-targets", "--", *CLIPPY]),
    ("tests, debug", ["cargo", "test", "--workspace", "--exclude", "cardshark-py", "--locked", "--no-fail-fast"]),
    ("tests, release", ["cargo", "test", "--workspace", "--exclude", "cardshark-py", "--locked", "--no-fail-fast", "--release"]),
    ("Python tests", [sys.executable, "ci/python_tests.py"]),
]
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


def check_here(place: str, all_debug: bool = True) -> int:
    start = time.perf_counter()
    home = Path(os.environ.get("CARGO_HOME", Path.home() / ".cargo")) / "bin"
    # Cargo's own warnings, such as an unused dependency, count as errors too.
    os.environ.update(CARGO_BUILD_WARNINGS="deny", PYTHONDONTWRITEBYTECODE="1")
    os.environ["PATH"] += os.pathsep + str(home)
    if cause := wrong_rust():
        return failed("Rust version", cause)
    for name, command in STEPS:
        began = time.perf_counter()
        note = ""
        if name == "tests, debug" and not all_debug:
            name, command = "tests, debug, binding only", BINDING_ONLY
        if command is None:
            from crate_rules import problems

            if found := problems(ROOT):
                return failed(name, "\n  ".join(["", *found]))
        else:
            done = subprocess.run(command, cwd=ROOT, text=True, encoding="utf-8", errors="replace",
                                  stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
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
            if name.startswith("tests"):
                counts = [sum(map(int, re.findall(rf"(\d+) {word};", done.stdout))) for word in ("passed", "ignored")]
                note = f"  {counts[0]} passed, {counts[1]} ignored"
            elif name == "Python tests":
                note = "  " + "; ".join(re.findall(r"^Python .+", done.stdout, re.M))
        print(f"  ok  {name:26} {time.perf_counter() - began:6.1f} s{note}", flush=True)
    only = "" if all_debug else ", with debug tests of the binding only; the container ran all"
    print(f"PASSED on {place} in {time.perf_counter() - start:.0f} s{only}. Python tests in 3.11 only; 3.15 runs in ci/wheel.py at the close", flush=True)
    return 0


def capital_letters(files: list[str]) -> list[str]:
    """Rust files whose names Linux would not find.

    Windows ignores case, also inside the container: `mod cards;` finds Cards.rs
    there and nowhere else. Clippy already wants module names in lower case. Git
    is asked, because it holds the name that others will get.
    """
    return [file for file in files if file.endswith(".rs") and file != file.lower()]


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    choice = parser.add_mutually_exclusive_group()
    choice.add_argument("--native", action="store_true", help="on this computer")
    choice.add_argument("--both", action="store_true", help="in the container, then on this computer")
    choice.add_argument("--inside", action="store_true", help=argparse.SUPPRESS)
    asked = parser.parse_args()
    if asked.inside:
        return check_here("the container")

    def git(*words: str) -> str:
        return subprocess.run(["git", *words], cwd=ROOT, capture_output=True, text=True).stdout.strip()

    changes = len(git("status", "--porcelain").splitlines())
    print(f"Commit {git('rev-parse', '--short', 'HEAD')}" + (f" with {changes} uncommitted changes" if changes else ""), flush=True)
    if found := capital_letters(git("ls-files", "--cached", "--others", "--exclude-standard").splitlines()):
        return failed("file names", f"Linux tells upper from lower case. Use lower case in: {', '.join(found)}")
    result = 0
    if not asked.native:
        from container import main as in_container

        result = in_container(["python", "ci/check.py", "--inside"])
    if not result and (asked.native or asked.both):
        from machine_lock import together

        result = together(f"check in {ROOT.name}", lambda: check_here(f"{platform.system()}, native", all_debug=asked.native))
    if not result and changes:
        print(f"Not in the commit: {changes} changed or new files. The result holds only with them.")
    return result


if __name__ == "__main__":
    sys.exit(main())
