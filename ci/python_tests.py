"""Build the install file of cardshark and run the Python tests against it.

    python ci/python_tests.py [--all-pythons] [--check] [words for pytest]

A part of ci/check.py. The tests run in the oldest Python that we support, and with
--all-pythons also in the newest; ci/wheel.py runs them in all at the close. Always
against the installed file, never against the source folder. Nothing is installed
into your own Python: on Windows, the environments lie in target/python. The
container has them already.
"""

import hashlib
import os
import re
import shutil
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
PYTHONS = ["3.11", "3.15.3"]
TARGET = Path(os.environ.get("CARGO_TARGET_DIR", ROOT / "target"))
PACKAGES = ROOT / "ci/python.txt"
CHECK_SECONDS = 2.0  # for one Python test in the check (charter 03); longer ones go to python/close
BUSY = "If other programs kept the computer busy, this is undecided: run the check once more while nothing else builds. That result counts; report both."
# Outside of every checkout, because it is 64 MB. Only uv and this file look there.
KEPT = Path(os.environ.get("ProgramData", "C:/ProgramData")) / "cardshark/python"


class Stop(Exception):
    """The check is red. The text says why."""


def run(*words, what: str, **more) -> subprocess.CompletedProcess:
    done = subprocess.run([str(word) for word in words], cwd=ROOT, text=True, encoding="utf-8", errors="replace",
                          stdout=subprocess.PIPE, stderr=subprocess.STDOUT, **more)
    if done.returncode:
        print(done.stdout)
        raise Stop(f"{what} failed, see above.")
    return done


def tool(name: str) -> str:
    """The full path of uv or maturin, in exactly the version of ci/tools.txt."""
    wanted = re.search(rf"^{name}==(\S+)", (ROOT / "ci/tools.txt").read_text(encoding="utf-8"), re.M)[1]
    usual = [Path.home() / ".local/bin", *Path(os.environ.get("LOCALAPPDATA", "/nowhere")).glob(f"Microsoft/WinGet/Packages/*.{name}_*")]
    found = shutil.which(name) or shutil.which(name, path=os.pathsep.join(map(str, usual)))
    if not found:
        raise Stop(f"{name} {wanted} is not installed. The container has it.")
    version = run(found, "--version", what=name).stdout.split()[1]
    if version != wanted:
        raise Stop(f"This needs {name} {wanted}, and {found} is {version}. The container has the right one.")
    return found


def environment(python: str, uv: str) -> Path:
    """The Python of an environment with NumPy and pytest. Made once, and again when ci/python.txt changes."""
    if "CARDSHARK_PYTHONS" in os.environ:  # set in ci/Dockerfile
        return Path(os.environ["CARDSHARK_PYTHONS"]) / python / "bin/python"
    folder = TARGET / "python" / f"{python}-{hashlib.sha256(PACKAGES.read_bytes()).hexdigest()[:8]}"
    inside = folder / ("Scripts/python.exe" if os.name == "nt" else "bin/python")
    if not (folder / "complete").exists():
        own = {"env": {**os.environ, "UV_PYTHON_INSTALL_DIR": str(KEPT), "UV_HTTP_RETRIES": "15"}}
        if python.count(".") == 2:  # a full version is ours; "3.11" is the one on this computer
            run(uv, "python", "install", python, "--no-bin", "--no-registry", what=f"Installing Python {python}", **own)
        run(uv, "venv", "--clear", "--no-python-downloads", "--python", python, folder, what=f"The environment for Python {python}", **own)
        run(uv, "pip", "install", "--python", inside, "--require-hashes", "--only-binary", ":all:", "-r", PACKAGES, what=f"NumPy and pytest for Python {python}", **own)
        (folder / "complete").touch()
    return inside


def install(wheel: Path, python: str, inside: Path, uv: str) -> None:
    """Our own file, as files of this environment alone.

    By default uv links to its cache. Then a file changed in one checkout changes in all, and the cache gives it
    again to later installs, even by copy and with --reinstall. So this neither links nor reads the cache.
    NumPy and pytest may stay linked: they come from files with a pinned hash, and nobody works on them."""
    run(uv, "pip", "install", "--python", inside, "--offline", "--no-index", "--no-deps", "--reinstall", "--no-cache", "--link-mode", "copy", wheel,
        what=f"Installing into Python {python}")


def built_from(root: Path = ROOT) -> str:
    """A number for all that decides what is installed. It changes with each source, setting, package and compiler."""
    files = [file for pattern in ("Cargo.*", "pyproject.toml", ".cargo/*", "crates/*/Cargo.toml", "crates/*/src/**/*.rs", "python/cardshark/**/*.py") for file in sorted(root.glob(pattern))]
    found = hashlib.sha256(subprocess.run(["rustc", "--version", "--verbose"], cwd=root, capture_output=True).stdout)
    for file in files:
        found.update(file.relative_to(root).as_posix().encode() + hashlib.sha256(file.read_bytes()).digest())
    return found.hexdigest()


def main(words: list[str]) -> None:
    os.environ["PATH"] += os.pathsep + str(Path(os.environ.get("CARGO_HOME", Path.home() / ".cargo")) / "bin")
    uv, maturin = tool("uv"), tool("maturin")
    every = "--all-pythons" in words  # the complete check takes 3.11 only, to stay within 240 s (charter 02)
    limit = CHECK_SECONDS if "--check" in words else None
    words = [word for word in words if word not in ("--all-pythons", "--check")]
    pythons = {python: environment(python, uv) for python in (PYTHONS if every else PYTHONS[:1])}
    out = TARGET / "wheels"
    shutil.rmtree(out, ignore_errors=True)
    source = built_from()
    run(maturin, "build", "--release", "--locked", "--interpreter", pythons[PYTHONS[0]], "--out", out, what="Building the install file")
    wheel, = out.glob("*.whl")
    print(wheel.name)
    (TARGET / "release/binding-built-from").write_text(source)  # python/benches/conftest.py compares it
    test(pythons, wheel, uv, words, limit)


def too_slow(output: str, limit: float) -> list[str]:
    """The tests whose setup, call and teardown, as pytest's --durations lists them, take longer together."""
    total: dict[str, float] = {}
    for seconds, test in re.findall(r"^(\d+\.\d+)s (?:setup|call|teardown) +(.+)$", output, re.M):
        total[test] = total.get(test, 0) + float(seconds)
    return [f"{test} {seconds:.2f} s" for test, seconds in total.items() if seconds > limit]


def test(pythons: dict[str, Path], wheel: Path, uv: str, words: list[str], limit: float | None = None) -> None:
    for python, inside in pythons.items():
        install(wheel, python, inside, uv)
        # -I: neither this folder nor the user's own packages can get in.
        timed = ["--durations=0", "--durations-min=0.01"] if limit else []
        done = subprocess.run([str(inside), "-I", "-B", "-m", "pytest", *timed, *words], cwd=ROOT, text=True, encoding="utf-8", errors="replace",
                              stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
        last = (done.stdout.splitlines() or [""])[-1]
        # A test that ends Python with 0 leaves no summary. Only python/close may skip all, for a system it does not concern.
        if done.returncode or not re.search(" passed" + ("| skipped" if any(word.startswith("python/close") for word in words) else ""), last):
            print(done.stdout)
            bad = re.findall(r"^(?:FAILED|ERROR) (\S+)", done.stdout, re.M)
            why = "there is no test" if done.returncode == 5 else "every test was skipped" if " skipped" in last and not done.returncode else ", ".join(dict.fromkeys(bad)) or f"pytest ended without a result, code {done.returncode}"
            raise Stop(f"in Python {python}: {why}")
        if limit and (slow := too_slow(done.stdout, limit)):
            raise Stop(f"in Python {python}, longer than {limit:.0f} s, which the check allows: {', '.join(slow)}. Move them to python/close. {BUSY}")
        count = {word: sum(map(int, re.findall(rf"(\d+) {word}", last))) for word in ("passed", "skipped")}
        print(f"Python {python}: {count['passed']} passed, {count['skipped']} skipped")


if __name__ == "__main__":
    sys.stdout.reconfigure(encoding="utf-8")
    try:
        main(sys.argv[1:])
    except Stop as reason:
        sys.exit(f"error: {reason}")
