"""Run a command in cardshark's official build container.

    python ci/container.py cargo test --workspace --locked

The image is built on first use, and again when one of its pins changes. While
somebody measures speed on this computer, it waits.
"""

import hashlib
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT / "ci"))
sys.dont_write_bytecode = True
from machine_lock import together


def image_tag() -> str:
    """Name the image after what goes into it, so an old one is never reused."""
    digest = hashlib.sha256()
    for name in ("ci/Dockerfile", "ci/tools.txt"):
        digest.update((ROOT / name).read_bytes())
    manifest = (ROOT / "Cargo.toml").read_text(encoding="utf-8")
    digest.update(re.search(r'^rust-version = ".*"$', manifest, re.M).group().encode())
    return f"cardshark-build:{digest.hexdigest()[:12]}"


def target_volume() -> str:
    """One volume per checkout.

    Cargo compares paths and times, and every checkout appears under the same
    path in the container. In a shared volume it could take the output of one
    checkout for that of another.
    """
    name = re.sub(r"[^A-Za-z0-9_.-]", "-", ROOT.name)
    return f"cardshark-target-{name}-{hashlib.sha256(str(ROOT).encode()).hexdigest()[:8]}"


def main(command: list[str]) -> int:
    if not command:
        print(__doc__)
        return 2
    return together(f"container of {ROOT.name}", lambda: run(command))


def run(command: list[str]) -> int:
    image = image_tag()
    if subprocess.run(["docker", "image", "inspect", image], capture_output=True).returncode != 0:
        if subprocess.run(["docker", "version"], capture_output=True).returncode != 0:
            print("Docker is not running. Start Docker Desktop and try again.", file=sys.stderr)
            return 1
        build = ["docker", "build", "--tag", image, "--file", str(ROOT / "ci/Dockerfile"), str(ROOT)]
        if subprocess.run(build).returncode != 0:
            return 1
    terminal = ["--interactive", "--tty"] if sys.stdin.isatty() and sys.stdout.isatty() else []
    return subprocess.run(
        ["docker", "run", "--rm", "--init", *terminal]
        + ["--mount", f"type=bind,source={ROOT},target=/cardshark"]
        + ["--mount", f"type=volume,source={target_volume()},target=/target"]
        + ["--mount", "type=volume,source=cardshark-cargo-registry,target=/opt/cargo/registry"]
        + [image, *command]
    ).returncode


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
