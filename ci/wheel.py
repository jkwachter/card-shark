"""Make the files that users install, one for each system, and check them.

    python ci/wheel.py            for Linux in the container, then for Windows
    python ci/wheel.py --native   only for this computer

One file serves Python 3.11 and every later version. It goes to dist/ only after it
passed. This takes a build of its own, so it is not part of ci/check.py.
"""

import os
import re
import shutil
import subprocess
import sys
import warnings
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
sys.dont_write_bytecode = True
from python_tests import PACKAGES, PYTHONS, ROOT, TARGET, Stop, environment, install, run, test, tool  # noqa: E402
from wheel_check import check_content, probe  # noqa: E402

LINUX = ["3.11", "3.12", "3.13", "3.14", "3.15.3"]
PERMITTED = {"MIT", "Apache-2.0", "BSD-2-Clause", "BSD-3-Clause", "ISC", "Zlib", "Unicode-3.0", "Unicode-DFS-2016"}  # P29, charter 03
CARGO = Path(os.environ.get("CARGO_HOME", Path.home() / ".cargo"))


def permitted(expression: str) -> bool:
    """Whether an SPDX expression such as "(MIT OR Apache-2.0) AND Unicode-3.0" leaves only licences of the list.
    ValueError if it is no expression, such as "MIT or Apache-2.0"."""
    words = re.findall(r"[()]|[^\s()]+", re.sub(r" WITH [\w.-]+", "", expression))
    known = {"AND": "&", "OR": "|", "(": "(", ")": ")"}  # & and | bind as AND and OR do in SPDX
    try:
        with warnings.catch_warnings():
            warnings.simplefilter("ignore", SyntaxWarning)  # "True (True)": 'bool' object is not callable
            found = eval(" ".join(known.get(word) or str(word.removesuffix("+") in PERMITTED) for word in words), {"__builtins__": {}}) if words else False
    except (SyntaxError, TypeError):
        found = None
    if not isinstance(found, bool):  # "MIT OR ()"
        raise ValueError(expression)
    return found


def shipped() -> dict[str, Path]:
    """The crates that are compiled into the binding, with the folders of their sources."""
    tree = run("cargo", "tree", "--locked", "-p", "cardshark-py", "-e", "normal,no-proc-macro", "--prefix", "none", "--format", "{p}|{l}", what="cargo tree").stdout
    found = {}
    for name, version, licence in re.findall(r"^(\S+) v(\S+)(?: \(.*\))?\|(.*)$", tree, re.M):
        if not name.startswith("cardshark-"):
            try:
                allowed = permitted(licence)
            except ValueError:
                raise Stop(f"{name} has the licence {licence!r}, which is no SPDX expression that ci/wheel.py can read. Ask before allowing it (P29)") from None
            if not allowed:
                raise Stop(f"{name} has the licence {licence}. Only these are allowed without asking the user (P29): {', '.join(sorted(PERMITTED))}")
            found[f"{name}-{version}"], = CARGO.glob(f"registry/src/*/{name}-{version}")
    return found


def collect_licences(crates: dict[str, Path], folder: Path) -> None:
    """Their texts, and that of Rust's own library. maturin takes all that lies in this folder."""
    shutil.rmtree(folder, ignore_errors=True)
    folder.mkdir()
    for crate, source in crates.items():
        for file in source.iterdir():
            if re.match("LICEN[CS]E|COPY|NOTICE", file.name, re.I):
                shutil.copyfile(file, folder / f"{crate}_{file.name}")
    rust = Path(run("rustc", "--print", "sysroot", what="rustc").stdout.strip())
    shutil.copyfile(rust / "share/doc/rust/COPYRIGHT-library.html", folder / "rust-library_COPYRIGHT.html")


def make() -> int:
    os.environ["PATH"] += os.pathsep + str(CARGO / "bin")
    run(sys.executable, "ci/test_wheel.py", what="The self-test of this tool")
    uv, maturin, crates = tool("uv"), tool("maturin"), shipped()
    pythons = {python: environment(python, uv) for python in (PYTHONS if os.name == "nt" else LINUX)}
    collect_licences(crates, ROOT / "licenses")
    flags = [f"--remap-path-prefix={CARGO}=cargo", f"--remap-path-prefix={ROOT}=cardshark", *(["-Clink-arg=/PDBALTPATH:%_PDB%"] if os.name == "nt" else [])]
    out = TARGET / "dist"
    shutil.rmtree(out, ignore_errors=True)
    run(maturin, "build", "--release", "--locked", "--interpreter", pythons["3.11"], "--target-dir", TARGET / "wheel", "--out", out,
        what="Building", env={**os.environ, "CARGO_ENCODED_RUSTFLAGS": "\x1f".join(flags)})
    wheel, = out.glob("*.whl")
    check_content(wheel, list(crates), Path.home())
    for python, full in pythons.items():
        empty = TARGET / "empty" / python
        run(uv, "venv", "--clear", "--no-python-downloads", "--python", full, empty, what="An empty environment")
        inside = empty / full.relative_to(full.parents[1])
        run(uv, "pip", "install", "--offline", "--no-build", "--python", inside, "--constraint", PACKAGES, wheel, what=f"Installing into an empty Python {python}")
        install(wheel, python, inside, uv)  # above, for NumPy, uv took its cache; what it holds of cardshark may be stale
        print(f"Python {python}: import in {probe([str(inside), '-I', '-B']):.2f} s", flush=True)
    test(pythons, wheel, uv, ["--ignore=python/tests/test_benches.py"])  # that one needs the binding of python_tests.py
    (ROOT / "dist").mkdir(exist_ok=True)
    shutil.copy(wheel, ROOT / "dist")
    print(f"Made dist/{wheel.name}, {wheel.stat().st_size / 1000:.0f} kB, with the licences of: {', '.join(crates)}, the library of Rust")
    return 0


def main() -> int:
    from container import main as in_container
    from machine_lock import together

    if "--inside" in sys.argv:
        return make()
    if "--native" not in sys.argv and (failed := in_container(["python", "ci/wheel.py", "--inside"])):
        return failed
    return together(f"wheel of {ROOT.name}", make)


if __name__ == "__main__":
    sys.stdout.reconfigure(encoding="utf-8")
    try:
        sys.exit(main())
    except Stop as reason:
        sys.exit(f"error: {reason}")
