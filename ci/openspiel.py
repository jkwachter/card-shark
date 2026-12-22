"""Run a script beside OpenSpiel, to compare cardshark with it (charter 03, task 9a; P28).

    python ci/openspiel.py <script.py> [words for it]

The script runs in the image cardshark-openspiel:<hash>, without a network, with this
checkout at /cardshark, where it may write its results. The first run downloads each
file of ci/openspiel.txt without its dependencies, checks its hash, and builds the
image from these files. ci/check.py never runs this, and cardshark never imports OpenSpiel.
"""

import hashlib
import os
import shutil
import subprocess
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
sys.dont_write_bytecode = True
from container import ROOT, image_tag  # noqa: E402
from container import main as in_container  # noqa: E402

PINS = ROOT / "ci/openspiel.txt"
WHEELS = Path(os.environ.get("CARGO_TARGET_DIR", ROOT / "target")) / "openspiel/wheels"
PLATFORMS = ["manylinux_2_28_x86_64", "manylinux2014_x86_64", "manylinux_2_17_x86_64", "any"]


def image() -> str:
    """Named after its pins, its Dockerfile and the build image, so that an old one is never reused."""
    digest = hashlib.sha256((PINS.read_bytes() + (ROOT / "ci/openspiel.Dockerfile").read_bytes()).replace(b"\r\n", b"\n") + image_tag().encode())
    return f"cardshark-openspiel:{digest.hexdigest()[:12]}"


def build(tag: str) -> int:
    if in_container(["true"]):  # the build image, which brings pip and Python 3.11
        return 1
    WHEELS.mkdir(parents=True, exist_ok=True)
    shutil.copyfile(PINS, WHEELS / "openspiel.txt")
    download = ["docker", "run", "--rm", "--name", "cardshark-openspiel-download", "--mount", f"type=bind,source={WHEELS},target=/w", image_tag(),
                "/opt/cardshark-tools/bin/python", "-m", "pip", "download", "--no-deps", "--only-binary", ":all:", "--python-version", "3.11",
                *(word for platform in PLATFORMS for word in ("--platform", platform)), "--require-hashes", "-r", "/w/openspiel.txt", "-d", "/w"]
    if subprocess.run(download).returncode:
        return 1
    return subprocess.run(["docker", "build", "--network", "none", "--build-arg", f"BASE={image_tag()}", "--tag", tag,
                           "--file", str(ROOT / "ci/openspiel.Dockerfile"), str(WHEELS)]).returncode


def main(words: list[str]) -> int:
    if not words:
        print(__doc__)
        return 2
    if subprocess.run([sys.executable, "ci/test_openspiel.py"], cwd=ROOT).returncode:
        return 1
    tag = image()
    if subprocess.run(["docker", "image", "inspect", tag], capture_output=True).returncode and build(tag):
        return 1
    return subprocess.run(["docker", "run", "--rm", "--network", "none", "--name", f"cardshark-openspiel-{os.getpid()}",
                           "--mount", f"type=bind,source={ROOT},target=/cardshark", tag, "python", *words]).returncode


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
