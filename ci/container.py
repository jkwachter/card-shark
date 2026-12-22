"""Run a command in cardshark's official build container.

    python ci/container.py cargo test --workspace --locked
    python ci/container.py --memory 1g python ci/python_tests.py --all-pythons python/limits

The image is built on first use, and again when one of its pins changes. While
somebody measures speed on this computer, it waits.
"""

import hashlib
import os
import re
import shutil
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT / "ci"))
sys.dont_write_bytecode = True
from machine_lock import together


def pinned_rust() -> str:
    manifest = (ROOT / "Cargo.toml").read_text(encoding="utf-8")
    found = re.search(r'^rust-version = "(\d+\.\d+\.\d+)"$', manifest, re.M)
    if not found:
        sys.exit('Cargo.toml needs the line rust-version = "1.2.3", with three numbers and nothing behind it.')
    return found[1]


def image_tag() -> str:
    """Name the image after what goes into it, so an old one is never reused."""
    digest = hashlib.sha256()
    for name in ("ci/Dockerfile", "ci/tools.txt", "ci/python.txt"):
        digest.update((ROOT / name).read_bytes())
    digest.update(pinned_rust().encode())
    return f"cardshark-build:{digest.hexdigest()[:12]}"


def checkout() -> str:
    """The name of this folder, as Docker allows it."""
    return re.sub(r"[^A-Za-z0-9_.-]", "-", ROOT.name)


def target_volume() -> str:
    """One volume per checkout.

    Cargo compares paths and times, and every checkout appears under the same
    path in the container. In a shared volume it could take the output of one
    checkout for that of another.
    """
    return f"cardshark-target-{checkout()}-{hashlib.sha256(str(ROOT).encode()).hexdigest()[:8]}"


def main(command: list[str]) -> int:
    if not command:
        print(__doc__)
        return 2
    memory = []
    if command[0] == "--memory" and len(command) > 2:  # no swap either, so that the limit holds
        memory, command = ["--memory", command[1], "--memory-swap", command[1]], command[2:]
    return together(f"container of {ROOT.name}", lambda: run(command, memory))


def run(command: list[str], memory: list[str]) -> int:
    if shutil.which("docker") is None:
        print("Docker is not installed, or not on the PATH.", file=sys.stderr)
        return 1
    if "," in str(ROOT):
        print(f"Docker cannot mount a folder with a comma in its name: {ROOT}", file=sys.stderr)
        return 1
    image = image_tag()
    found = subprocess.run(["docker", "image", "inspect", image], capture_output=True, text=True, encoding="utf-8", errors="replace")
    if found.returncode != 0:
        if subprocess.run(["docker", "version"], capture_output=True).returncode != 0:
            print("Docker is not running. Start Docker Desktop and try again.", file=sys.stderr)
            return 1
        if "no such image" not in found.stderr.lower():  # a busy Docker fails too; a build would then take minutes for nothing
            print(f"Docker cannot say whether the image {image} exists: {found.stderr.strip()}", file=sys.stderr)
            return 1
        build = ["docker", "build", "--tag", image, "--file", str(ROOT / "ci/Dockerfile"), str(ROOT)]
        if subprocess.run(build).returncode != 0:
            return 1
    terminal = ["--interactive", "--tty"] if sys.stdin.isatty() and sys.stdout.isatty() else []
    return subprocess.run(
        ["docker", "run", "--rm", "--init", "--name", f"cardshark-{checkout()}-{os.getpid()}", *terminal, *memory]
        + ["--mount", f"type=bind,source={ROOT},target=/cardshark"]
        + ["--mount", f"type=volume,source={target_volume()},target=/target"]
        + ["--mount", "type=volume,source=cardshark-cargo-home,target=/cargo"]
        + [image, *command]
    ).returncode


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
