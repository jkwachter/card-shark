# Building cardshark

cardshark is at its start. This builds the engine in Rust and the Python package. There is no release yet.

| | Status |
|---|---|
| Linux container | **The official build.** If builds disagree, its result counts. |
| Windows, native | Supported. Every change must also build and pass here. |

Run all commands in the top folder of the repository.

## What you need

- **Python 3.11 or later,** to start the commands below.
- **Docker, running,** for everything in the container. The container brings its own Rust, Pythons and tools, fixed in `ci/Dockerfile`, `ci/tools.txt` and `ci/python.txt`.
- **For the Windows file and for `--native`, also:** Python 3.11; Rust in the version of `rust-version` in `Cargo.toml`, through rustup; maturin and uv in the versions of `ci/tools.txt`. uv fetches Python 3.15 itself.
- **A network the first time.** The image, the crates, Python 3.15 and the packages of `ci/python.txt` are downloaded once and kept.

## Is my change safe?

```
python ci/check.py
```

This runs every check in the official container and stops at the first failure, with its cause: which crate may depend on what, Rust files that belong to no program, format, lint, the tests in the debug and the release build, and the Python tests. Cargo's warnings count as errors. `--native` runs the same checks on your computer, and `--both` runs them in both places at once, which every review needs; each result is printed when both are done (`--one-after-other` keeps the old order). With `--both`, your computer runs in debug only the tests of the binding, because the container has run them all; the release tests run in both places.

`PASSED` means no more than this list says. These things stay green:

- **Code for the other system.** The container does not compile Windows-only code, and Windows does not compile Linux-only code. This is why a review needs `--both`.
- **Code behind a Cargo feature,** even if it does not compile. There is no feature yet.
- **A file whose `mod` line is switched off** by `cfg` or stands in a block comment, with its tests.
- **An example that panics** when somebody runs it. Examples are only compiled.
- **A cast in code that exists only in release builds.** Lint looks at the debug build.
- **An ignored test,** which is counted in the output, and a test that calls `exit(0)`, which silently ends all tests of its program.
- **A doctest whose own code behaves differently in release.** It is always built with debug assertions.
- **A broken link in the documentation.**
- **Some file names that Linux would not find:** `#[path = "Extra.rs"]` with a file `extra.rs`, the ending `.RS`, names with letters outside ASCII, and any name in a copy without Git.
- **Files that are not committed.** They are checked as if they were. The last line then says so; quote it in a review.
- **A fault that only a debug build on Windows shows,** with `--both`: there, only the binding's tests run in debug. The same tests run in release on Windows and in debug in the container. `--native` alone runs all.
- **The other Pythons.** The Python tests run in 3.11 with NumPy 1.26 only. `ci/wheel.py` runs them at the close in 3.15 with NumPy 2.5 too, and in the container in all five; `python ci/python_tests.py --all-pythons` adds 3.15 at any time. A branch that changes `crates/cardshark-py`, `python/cardshark`, `python/tests` or `ci/python.txt` runs it before its review and quotes the two result lines: reference counts, the garbage collector and NumPy's handling of memory can differ in 3.14 and later, although the file is the same for all Pythons.
- **A failed debug assertion that only Python reaches.** The Python tests use the release build. Overflow checks are on.
- **A skipped Python test,** which is counted in the output.
- **The engine without Python installed.** The rules look at dependencies; the container itself contains Python.

An `#[allow(...)]` needs a reason: `#[allow(lint, reason = "...")]`.

## Where does a test go?

In `tests/all/main.rs` of its crate, with a `mod` line for its file; for `cardshark-batch`, in `tests/engine/main.rs`. Cargo would also accept a new program beside it, but the release build optimizes every program as a whole, which takes each check several seconds. The check is red if a file has no `mod` line. A program has only one allocator: a test that replaces it does so for all others in its program, and must count for each thread.

```
cargo test -p cardshark-games --test all decks::
```

Whatever concerns Python goes to `python/tests`, in any `.py` file. `cargo test` leaves `cardshark-py` out, because it only runs inside Python, and the check refuses a Rust test there.

```
python ci/python_tests.py -k version
```

This builds the install file, installs it into the environment of Python 3.11 (`--all-pythons`: also 3.15) and runs the tests there, never against the source folder. A warning counts as an error. On Windows the environments lie in `target/python`. Python 3.15, when it is asked for, is downloaded once to `C:\ProgramData\cardshark\python`; nothing is installed into your own Python.

Tests of what happens when memory runs out go to `python/limits`. They need a container with a limit, so the regular check does not run them; `python ci/check.py --close --both` does, after the rest of its container half. To run them alone, after the check, when the engine is built, or the build itself may hit the limit:

```
python ci/container.py --memory 1g python ci/python_tests.py --all-pythons python/limits
```

**A test may not take long.** The tests of `cardshark-algos` may run 2 s in release and 6 s in debug together, compiling not counted, and one Python test 2 s; the check is red above that and names them. A longer test is marked for the close: `#[ignore = "why"]` in Rust, a file in `python/close` in Python. This runs them, in release, and a review of such a branch quotes its last lines:

```
python ci/check.py --close --both
```

Debug tests are lightly optimized, because without that they take most of the check. Overflow checks and debug assertions stay on, and the check is red without them.

## The files that users install

```
python ci/wheel.py
```

This makes one file for Linux in the container and one for Windows, and puts both into `dist/` once they have passed. `--native` makes only the one for your computer. Each file serves Python 3.11 and every later version. It is not part of the check, because it builds the engine once more. Run it at the end of an iteration, and whenever the package or its dependencies change.

It installs the file into empty environments, without network, with only NumPy beside it: in all five Pythons in the container, in 3.11 and 3.15 on Windows. `import cardshark` there must take at most a second, use no network, start no program and not ask for an ML library. Python reports these things about itself; what the engine in Rust does, it cannot see. Then all Python tests run.

The file holds the Python package, the engine, `NOTICE` with the code we adapted from others, and the licence texts of every crate in it and of Rust's library. A crate whose licence leaves anything but MIT, Apache-2.0, BSD, ISC, Zlib or Unicode is refused (P29), and so is a Python dependency not listed in `RUNTIME` of `ci/wheel_check.py`, and a file that names a folder of your computer.

## Comparing with OpenSpiel

```
python ci/openspiel.py <script.py>
```

This runs a script beside OpenSpiel 2.0.2, in an image of its own (`cardshark-openspiel:<hash>`), without a network, with this checkout at `/cardshark`, where the script writes its results. The first run downloads each file of `ci/openspiel.txt` without its dependencies, checks its hash and builds the image from those files. OpenSpiel serves only to compare (P28): the check never runs this, cardshark never imports it, and nothing of it ships. `ci/test_openspiel.py` keeps it so.

## How fast is it?

Build the benchmark first. Cargo then names the program, which you measure:

```
python ci/machine_lock.py cargo bench --locked -p cardshark-bench --no-run
python ci/measure.py -- target/release/build/cardshark-bench/.../leduc-....exe --bench --output-format bencher
```

[criterion](https://bheisler.github.io/criterion.rs/book/) repeats, times and calculates. Add `random` or `recorded` to run only the benchmarks with that name. Without `--bench` it would only try them out, and there is no figure. Do not run `cargo bench` alone: nothing would tell you that the computer was busy.

`ci/measure.py` watches the computer, which criterion does not. It waits until no check runs in any checkout, keeps others from starting one, and puts the benchmark on one processor with high priority. Before that it lints `cardshark-bench`, which the check leaves out, and asks Cargo whether the program belongs to the present source, settings and compiler. Then it shows what the benchmark printed, or:

| It ends with | Because |
|---|---|
| REFUSED | The program is not the one that Cargo builds now. Or the computer runs on battery, a container runs, somebody builds, or other programs keep more than three processors, or the other half of our core, busy. An idle Docker engine is fine. |
| VOID, no figures | One of these began during the measurement, the computer slept, the processor was more than 3% faster or slower after it than before it, or a part of the benchmark had no high priority |

A processor that slows down and recovers during one run goes unnoticed. The same laptop can also be a third slower for hours without any visible reason; the report gives its speed now, in percent of the best before. So take three measurements at least 10 minutes apart where a figure matters, and report all of them.

**Through Python,** benchmarks stand in `python/benches` and use [pytest-benchmark](https://pytest-benchmark.readthedocs.io/). They are not part of the check. A limit is an `assert` on `benchmark.stats` in the benchmark; the run is then red, but only a run that is not void counts.

```
python ci/python_tests.py
python ci/measure.py -- target/python/3.11-.../Scripts/python.exe -I -B -m pytest python/benches
```

The first line builds and installs the binding. The report says which one was measured. A debug build is refused, and so is one from another source, setting or compiler than the present ones. `test_nothing` shows what a benchmark of nothing takes.

`test_leduc` times one step of 256 Leduc tables in four kinds, ten runs each, and ends with the median of the runs. A fast step counts only if it is right: before the runs, every column of every step is compared with a fingerprint, and the last step of each run with those steps. If a change of the columns is intended, the check says so too, in `test_speed_fingerprint`; pin the new fingerprint in `test_leduc.py`.

`cargo bench` builds with the settings of `release`. The crate rules refuse a `[profile.bench]` that would change that. Put `python ci/machine_lock.py` in front of other heavy work, such as `cargo build`, so that it waits for a measurement.

It works on Windows only, because speed is measured there. Every result goes to `C:\ProgramData\cardshark\measurements`, with commit, changed files, compiler, profile, power plan, load and Docker state, and without the names of user and computer.

## Linux container

You need Docker (on Windows: Docker Desktop, started) and Python 3.

```
python ci/container.py cargo build --workspace --locked
python ci/container.py cargo test --workspace --locked
```

`ci/container.py` runs any command in the container. The first call builds the image, which downloads about 1 GB and takes 2.7 GB on disk. A later call builds it again if the Rust version, `ci/Dockerfile`, `ci/tools.txt` or `ci/python.txt` changed.

- **Your source folder** is mounted, so edits count at once, and a command that changes files changes yours.
- **Build output** goes to a Docker volume, one for each checkout, named `cardshark-target-...`. Downloaded crates are kept in `cardshark-cargo-home`, which all checkouts share.
- **Upper and lower case:** on Windows and macOS, the container sees your folder as the system does, which ignores case. `mod cards;` with a file `Cards.rs` builds there and fails on Linux. Write the names of Rust files in lower case.
- **Git** does not work in the container if your checkout is a Git worktree. Ask it on your computer.
- **In Git Bash,** absolute paths in the command are changed (`/target` becomes a Windows path); write `//target`. Variables set on your computer do not reach the container.

When you delete a checkout, delete its volume too. Otherwise another checkout at the same place could run its old output. Images of earlier versions also stay until you delete them:

```
docker volume ls --filter name=cardshark-target
docker volume rm <name>
docker images cardshark-build
docker rmi <image>
```

The container is for x86-64. It is the oldest Linux our packages support, manylinux 2_28.

## Windows

You need:

- **Rust 1.100.1 or newer,** installed with [rustup](https://rustup.rs). Cargo refuses an older version.
- **Visual Studio Build Tools** with the workload "Desktop development with C++". Rust uses its linker.
- **Only for the Python package: Python 3.11, uv 0.14.0 and maturin 1.16.0.** The scripts also find uv and maturin where winget and `uv tool install` put them.

Then:

```
cargo build --workspace --locked
cargo test --workspace --locked
```

If `cargo` is not found, open a new terminal. Programs started before Rust was installed do not see it.

## Versions

| What | Version | Set in |
|---|---|---|
| Rust | 1.100.1 | `Cargo.toml`, as `rust-version` |
| Base image | manylinux 2_28, 2026.12.11-1 | `ci/Dockerfile`, with its digest |
| maturin, uv | 1.16.0, 0.14.0 | `ci/tools.txt`, with their hashes |
| NumPy, pytest | 1.26.4 and 2.5.5, 9.2.0 | `ci/python.txt`, with their hashes |
| Pythons of the tests | 3.11 in the check, 3.15.3 with `--all-pythons` | `ci/python_tests.py` and `ci/Dockerfile` |

The container uses exactly these. `cargo build` on your computer also accepts a newer Rust; the check does not.

There is deliberately no `rust-toolchain.toml`: with an exact version in it, rustup downloads that toolchain even if the same version is already installed as `stable`.

`--locked` stops the build if `Cargo.lock` does not match the manifests, instead of changing it quietly.

## Crates

| Crate | Content | May depend on |
|---|---|---|
| `cardshark-core` | What every game shares | no other cardshark crate |
| `cardshark-games` | The rules of the games | `cardshark-core` |
| `cardshark-batch` | Steps many games at once | `cardshark-core` |
| `cardshark-py` | The binding to Python | the other three |

The tests, examples and benchmarks of `cardshark-batch` may also use `cardshark-games`. Only `cardshark-py` may depend on Python, so the engine can be built and tested without it. The check refuses anything else; its rules are in `ci/crate_rules.py`.
