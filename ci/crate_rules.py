"""Rules for the crates: which may depend on what, no build without its checks, and no file that nobody builds.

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
    "cardshark-bench": (set(), {"cardshark-core", "cardshark-games", "cardshark-batch", "cardshark-algos"}),  # no user gets it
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

    if "bench" in manifest.get("profile", {}):
        found.append("Cargo.toml has a [profile.bench]. Benchmarks must be built like what users get, so only [profile.release] may say how.")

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


def left_out(root: Path, folders: list[Path], manifests: list[dict]) -> list[str]:
    """Rust files that belong to no program or library. Cargo ignores them quietly, with the tests in them.

    It reads the `mod` lines as text. So it also accepts one that `cfg` switches
    off or that stands in a block comment.
    """
    files = {file.resolve() for folder in [*folders, root / "tests"] for file in folder.rglob("*.rs")}
    todo = []
    for folder, manifest in zip(folders, manifests):
        starts = ["build.rs", "src/lib.rs", "src/main.rs", *(f"{kind}/{name}" for kind in ("src/bin", "tests", "examples", "benches") for name in ("*.rs", "*/main.rs"))]
        todo += [file for start in starts for file in folder.glob(start)]
        todo += [folder / target["path"] for kind in ("test", "example", "bench", "bin") for target in manifest.get(kind, []) if "path" in target]
        todo += [folder / manifest["lib"]["path"]] if "path" in manifest.get("lib", {}) else []
    todo = [(file.resolve(), file.parent.resolve()) for file in todo]
    while todo:
        file, below = todo.pop()  # `mod x;` in this file means x.rs or x/mod.rs in the folder `below`
        if file not in files:
            continue
        files.remove(file)
        for path, name in re.findall(r'^[ \t]*(?:#\[path = "(.+?)"\]\s*)?(?:#\[.*\]\s*)*(?:pub(?:\(.+?\))? )?mod (\w+);', file.read_text(encoding="utf-8"), re.M):
            if path:
                todo.append(((file.parent / path).resolve(), (file.parent / path).resolve().parent))
            else:
                todo += [(below / f"{name}.rs", below / name), (below / name / "mod.rs", below / name)]
    return [f"{file.relative_to(root.resolve()).as_posix()} belongs to no program, so nothing in it runs. Add its `mod` line, for a test in main.rs of the tests." for file in sorted(files)]


def tests_nobody_runs(root: Path) -> list[str]:
    """Rust tests in the binding. It runs only inside Python, so the check leaves it out of `cargo test`."""
    files = sorted((root / "crates/cardshark-py").rglob("*.rs"))
    return [f"{file.relative_to(root).as_posix()} has a Rust test, which nobody runs. Write it in Python, in python/tests."
            for file in files if re.search(r"^\s*#\[test\]", file.read_text(encoding="utf-8"), re.M)]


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
    manifests = {path: read(path) for path in sorted(p for member in workspace["members"] for p in root.glob(f"{member}/Cargo.toml"))}
    for manifest_path, manifest in manifests.items():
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
    found += tests_nobody_runs(root)
    found += left_out(root, [path.parent for path in manifests], list(manifests.values()))
    found += [f"{crate} is new. Add it to ALLOWED in ci/crate_rules.py, with what it may depend on." for crate in sorted(ours - ALLOWED.keys())]
    return found
