"""Which crates may depend on what. Read from the manifests, so it needs no build.

Cargo accepts any dependency. Without this check, a wrong one would surface
only when somebody wants the engine without Python, or a tenth game.
"""

import re
import tomllib
from pathlib import Path

# crate: (what it may use, what only its tests, examples and benchmarks may use in addition)
ALLOWED = {
    "cardshark-core": (set(), set()),
    "cardshark-games": ({"cardshark-core"}, set()),
    "cardshark-batch": ({"cardshark-core"}, {"cardshark-games"}),
    "cardshark-algos": ({"cardshark-core"}, {"cardshark-games"}),
    "cardshark-py": ({"cardshark-core", "cardshark-games", "cardshark-batch", "cardshark-algos"}, set()),
}
MAY_USE_PYTHON = {"cardshark-py"}
PYTHON = re.compile(r"^(pyo3|python3?-sys|cpython|numpy|rustpython)($|-)")


def dependencies(manifest: dict, kinds: tuple[str, ...], shared: dict) -> set[str]:
    """Package names in the given tables, also under [target.*], renamed or inherited."""
    found = set()
    for table in [manifest, *manifest.get("target", {}).values()]:
        for kind in kinds:
            for name, spec in table.get(kind, {}).items():
                if isinstance(spec, dict) and spec.get("workspace"):
                    spec = shared.get(name, {})
                found.add(spec.get("package", name) if isinstance(spec, dict) else name)
    return found


def path_to_python(crate: str, edges: dict[str, set[str]]) -> list[str] | None:
    """The chain of packages from a crate to a Python one, according to Cargo.lock."""
    queue, seen = [[crate]], {crate}
    while queue:
        path = queue.pop(0)
        for name in sorted(edges.get(path[-1], ())):
            if PYTHON.match(name):
                return [*path, name]
            if name not in seen:
                seen.add(name)
                queue.append([*path, name])
    return None


def problems(root: Path) -> list[str]:
    workspace = tomllib.loads((root / "Cargo.toml").read_text(encoding="utf-8"))["workspace"]
    shared = workspace.get("dependencies", {})
    lock = tomllib.loads((root / "Cargo.lock").read_text(encoding="utf-8"))
    edges: dict[str, set[str]] = {}
    for package in lock.get("package", []):
        edges.setdefault(package["name"], set()).update(d.split()[0] for d in package.get("dependencies", []))

    found = []
    for manifest_path in sorted(p for member in workspace["members"] for p in root.glob(f"{member}/Cargo.toml")):
        manifest = tomllib.loads(manifest_path.read_text(encoding="utf-8"))
        crate = manifest["package"]["name"]
        if crate not in ALLOWED:
            found.append(f"{crate} is new. Add it to ALLOWED in ci/crate_rules.py, with what it may depend on.")
            continue
        built = dependencies(manifest, ("dependencies", "build-dependencies"), shared)
        tested = dependencies(manifest, ("dev-dependencies",), shared)
        normal, for_tests = ALLOWED[crate]
        ours = {name for name in built | tested if name.startswith("cardshark-")} - {crate}
        for name in sorted(ours - normal - (for_tests - built)):
            allowed = ", ".join(sorted(normal)) or "no other cardshark crate"
            extra = f" (its tests also {', '.join(sorted(for_tests))})" if for_tests else ""
            found.append(f"{crate} depends on {name}. It may depend on: {allowed}{extra}.")
        if crate not in MAY_USE_PYTHON:
            edges.setdefault(crate, set()).update(built | tested)
            path = path_to_python(crate, edges)
            if path:
                found.append(f"{' -> '.join(path)}: the engine must build without Python. Only cardshark-py may use it.")
    return found
