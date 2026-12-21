"""What must hold for the file that users install. Used by ci/wheel.py; ci/test_wheel.py breaks each rule once."""

import os
import re
import subprocess
import zipfile
from pathlib import Path

from python_tests import Stop

# What users get with cardshark (P29). A new line here is reviewed for its licence (PERMITTED),
# for what it does that cardshark itself should not, and for the time of `import cardshark`.
RUNTIME = [b"numpy>=1.26"]

# Runs in an empty environment. Python reports what it starts, connects to and tries to import, but not what Rust does.
PROBE = """
import sys, time
bad = []
def watch(event, words):
    if event.startswith(("socket.", "subprocess.", "os.exec", "os.fork", "os.posix_spawn", "os.spawn", "os.startfile", "os.system", "_winapi.CreateProcess")):
        bad.append(event)
    if event == "import" and words[0].split(".")[0] in {"torch", "jax", "jaxlib", "tensorflow", "onnxruntime", "flax", "keras", "pyspiel", "open_spiel"}:
        bad.append("import " + words[0])
sys.addaudithook(watch)
start = time.perf_counter()
import cardshark
took = time.perf_counter() - start
print("bad:", *sorted(set(bad)))
print("seconds:", took)
"""


def probe(python: list[str]) -> float:
    """Seconds for `import cardshark`: the best of three, because other programs can slow down any of them."""
    times = []
    for _ in range(3):
        done = subprocess.run([*python, "-c", PROBE], capture_output=True, text=True, env={key: os.environ[key] for key in ("SYSTEMROOT", "TEMP") if key in os.environ})
        if done.returncode:
            raise Stop(f"import cardshark fails: {done.stderr.strip().splitlines()[-1]}")
        bad, seconds = re.search(r"bad:(.*)\nseconds: (.*)", done.stdout).groups()
        if bad:
            raise Stop(f"import cardshark does what it must not:{bad}")
        times.append(float(seconds))
    if min(times) > 1:
        raise Stop(f"import cardshark takes {min(times):.1f} s; allowed is 1 s")
    return min(times)


def check_content(wheel: Path, crates: list[str], home: Path) -> None:
    """Refuses a file with other things inside than the package, with a text missing, or with names of folders here."""
    with zipfile.ZipFile(wheel) as file:
        inside = {name: file.read(name) for name in file.namelist()}
    if odd := [name for name in inside if not re.match(r"cardshark/[\w/]+\.(py|pyi|pyd|so|abi3\.so|typed)$|cardshark-[\d.]+\.dist-info/", name)]:
        raise Stop(f"{wheel.name} contains {', '.join(odd)}")
    # A COPYRIGHT or NOTICE often only points to the text, so each crate needs one named LICENSE or COPYING.
    wanted = {"LICENSE": "LICENSE$", "NOTICE": "NOTICE$", "rust-library": "licenses/rust-library_"} | {crate: f"licenses/{re.escape(crate)}_(LICEN[CS]E|COPYING)" for crate in crates}
    for crate, pattern in wanted.items():
        if not any(re.search(f"/licenses/{pattern}", name, re.I) for name in inside):
            raise Stop(f"{wheel.name} has no licence text of {crate}")
    here = re.compile(re.escape(home.as_posix()).replace("/", r"[\\/]+").encode(), re.I)
    if named := [name for name, content in inside.items() if here.search(content)]:
        raise Stop(f"{wheel.name} names a folder of this computer in {', '.join(named)}")
    needs = re.findall(rb"^Requires-Dist: (.*)$", next(text for name, text in inside.items() if name.endswith("/METADATA")), re.M)
    if needs != RUNTIME or "-cp311-abi3-" not in wheel.name:
        raise Stop(f"{wheel.name} needs {needs}. It must serve every Python from 3.11, and need only RUNTIME of ci/wheel_check.py")
