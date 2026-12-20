"""Rules for the manifests: which crates may depend on what, and no build without its checks.

Cargo accepts any dependency. Without this check, a wrong one would surface
only when somebody wants the engine without Python, or a tenth game. Nothing is
built for it.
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
# Cargo still reads these spellings. Only one spelling is allowed, so that no edge is overlooked.
OLD_SPELLING = {"dev_dependencies": "dev-dependencies", "build_dependencies": "build-dependencies"}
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


def read(file: Path) -> dict:
    try:
        return tomllib.loads(file.read_text(encoding="utf-8"))
    except (tomllib.TOMLDecodeError, UnicodeDecodeError) as error:
        raise ValueError(f"{file} is not valid: {error}") from error


def unchecked(root: Path, manifest: dict) -> list[str]:
    """Every place that lets a build go on with a number that does not fit, or a debug build without its assertions.

    Read here and not tested in Rust, because a profile can exempt one crate and
    a test in another crate would not notice.
    """
    found = []
    if manifest.get("profile", {}).get("release", {}).get("overflow-checks") is not True:
        found.append("Cargo.toml must set overflow-checks = true in [profile.release]. Otherwise release builds go on with wrong numbers.")

    def walk(table: dict, path: str) -> None:
        for key, value in table.items():
            if isinstance(value, dict):
                walk(value, f"{path}.{key}")
            elif key in ("overflow-checks", "debug-assertions") and value is not True and path != "profile.release":
                found.append(f"Cargo.toml switches {key} off in [{path}]. They must stay on.")

    walk(manifest.get("profile", {}), "profile")
    for file in (root / ".cargo/config.toml", root / ".cargo/config"):
        for key in ("overflow-checks", "debug-assertions"):
            if file.exists() and key in file.read_text(encoding="utf-8"):
                found.append(f".cargo/{file.name} mentions {key}. Only Cargo.toml may set them.")
    return found


def problems(root: Path) -> list[str]:
    try:
        return _problems(root)
    except ValueError as error:
        return [str(error)]


def _problems(root: Path) -> list[str]:
    top = read(root / "Cargo.toml")
    workspace = top["workspace"]
    shared = workspace.get("dependencies", {})
    lock = read(root / "Cargo.lock")
    edges: dict[str, set[str]] = {}
    for package in lock.get("package", []):
        edges.setdefault(package["name"], set()).update(d.split()[0] for d in package.get("dependencies", []))

    found = unchecked(root, top)
    # A package without a source is code in this repository, even if no list names its folder.
    ours = {package["name"] for package in lock.get("package", []) if "source" not in package}
    for manifest_path in sorted(p for member in workspace["members"] for p in root.glob(f"{member}/Cargo.toml")):
        manifest = read(manifest_path)
        crate = manifest.get("package", {}).get("name")
        if crate is None:
            raise ValueError(f"{manifest_path} has no name in [package].")
        ours.add(crate)
        if crate not in ALLOWED:
            continue
        for table in [manifest, *manifest.get("target", {}).values()]:
            found += [f"{crate} uses the old spelling [{old}]. Write [{new}]." for old, new in OLD_SPELLING.items() if old in table]
        built = dependencies(manifest, ("dependencies", "build-dependencies"), shared)
        tested = dependencies(manifest, ("dev-dependencies",), shared)
        normal, for_tests = ALLOWED[crate]
        # Local crates that the table does not know are refused below, as new.
        others = {name for name in built | tested if name in ALLOWED or name.startswith("cardshark-")} - {crate}
        for name in sorted(others - normal - (for_tests - built)):
            allowed = ", ".join(sorted(normal)) or "no other cardshark crate"
            extra = f" (its tests also {', '.join(sorted(for_tests))})" if for_tests else ""
            found.append(f"{crate} depends on {name}. It may depend on: {allowed}{extra}.")
        if crate not in MAY_USE_PYTHON:
            edges.setdefault(crate, set()).update(built | tested)
            path = path_to_python(crate, edges)
            if path:
                found.append(f"{' -> '.join(path)}: the engine must build without Python. Only cardshark-py may use it.")
    found += [f"{crate} is new. Add it to ALLOWED in ci/crate_rules.py, with what it may depend on." for crate in sorted(ours - ALLOWED.keys())]
    return found
