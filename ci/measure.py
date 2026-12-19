"""Measure how fast a program is, or refuse if the figure could not be trusted.

    python ci/measure.py target/release/examples/leduc.exe --games 1000000
    python ci/measure.py --metric steps/s --at-least 120000 target/release/bridge.exe
    python ci/measure.py --old ../before/target/release/leduc.exe target/release/leduc.exe

It measures seconds from start to end, or, with --metric NAME, the number that the
program itself prints in a line "NAME: 123456". Build first, then measure the
program itself, never `cargo run`. Windows only, on one processor.

Exit codes: 0 measured, 1 the program failed, 2 wrong use, 3 refused, 4 void.
"""

import argparse
import ctypes
import hashlib
import json
import os
import platform
import random
import re
import shutil
import subprocess
import sys
import time
from datetime import datetime
from pathlib import Path
from statistics import median

sys.path.insert(0, str(Path(__file__).resolve().parent))
sys.dont_write_bytecode = True
from machine_lock import FOLDER, NOT_RUN, PATIENCE, Busy, machine  # noqa: E402

RUNS = 10
MAX_LOAD = 3.0  # processors that other programs may keep busy
MAX_NEIGHBOUR = 0.3  # how busy others may keep the other half of our core; a full one costs us about a quarter
MAX_DRIFT = 3.0  # percent between the fastest and the slowest calibration
UNSEEN = 10.0  # percent that other programs may cost without any other sign
SHORTEST = 0.2  # seconds; below this, starting the program is what we would measure
BUILDERS = {"cargo.exe", "rustc.exe", "clippy-driver.exe", "link.exe", "cl.exe"}
VOID = 4


class Refused(Exception):
    """No measurement under these conditions."""


class Failed(Exception):
    """The measured program is at fault."""


def ask(*command: str, cwd=None) -> str | None:
    """What a program prints, or None if it fails or is missing."""
    try:
        done = subprocess.run(command, cwd=cwd, capture_output=True, text=True, errors="replace", timeout=60)
    except (OSError, subprocess.TimeoutExpired):
        return None
    return done.stdout.strip() if done.returncode == 0 else None


# --- This process and everything it starts


class _Limits(ctypes.Structure):
    _fields_ = [("times", ctypes.c_int64 * 2), ("flags", ctypes.c_uint32), ("sizes", ctypes.c_size_t * 2),
                ("processes", ctypes.c_uint32), ("affinity", ctypes.c_size_t), ("priority", ctypes.c_uint32),
                ("scheduling", ctypes.c_uint32), ("io", ctypes.c_uint64 * 6), ("memory", ctypes.c_size_t * 4)]


class _Used(ctypes.Structure):
    _fields_ = [("times", ctypes.c_int64 * 4), ("counts", ctypes.c_uint32 * 4)]


class _Processor(ctypes.Structure):
    _fields_ = [("times", ctypes.c_int64 * 5), ("count", ctypes.c_uint32)]


class Job:
    """Puts us and all we start on one processor, and counts the time we use.

    It is always the same one, because the cores of one chip differ by some percent.

    If we die, Windows stops the measured program too. Otherwise it would go on
    without the lock and disturb the next measurement.
    """

    def __init__(self) -> None:
        self.windows = ctypes.WinDLL("kernel32", use_last_error=True)
        self.windows.CreateJobObjectW.restype = ctypes.c_void_p
        self.windows.GetCurrentProcess.restype = ctypes.c_void_p
        self.handle = ctypes.c_void_p(self.windows.CreateJobObjectW(None, None))
        self.processor = max(os.cpu_count() - 4, 0)  # one half of the last core but one
        limits = _Limits(flags=0x2000 | 0x10, affinity=1 << self.processor)  # end with us; one processor
        us = ctypes.c_void_p(self.windows.GetCurrentProcess())
        if not (self.windows.SetInformationJobObject(self.handle, 9, ctypes.byref(limits), ctypes.sizeof(limits))
                and self.windows.AssignProcessToJobObject(self.handle, us)
                and self.windows.SetPriorityClass(us, subprocess.HIGH_PRIORITY_CLASS)):
            raise ctypes.WinError(ctypes.get_last_error())

    def clock(self) -> tuple[float, float, float]:
        """Seconds now, and processor seconds used by others: everywhere, and on the other half of our core."""
        idle, kernel, user = (ctypes.c_uint64() for _ in range(3))
        self.windows.GetSystemTimes(ctypes.byref(idle), ctypes.byref(kernel), ctypes.byref(user))
        used = _Used()
        self.windows.QueryInformationJobObject(self.handle, 1, ctypes.byref(used), ctypes.sizeof(used), None)
        everybody = kernel.value + user.value - idle.value  # Windows counts idle time as kernel time
        each = (_Processor * os.cpu_count())()
        ctypes.WinDLL("ntdll").NtQuerySystemInformation(8, each, ctypes.sizeof(each), None)
        idle, kernel, user = each[self.processor ^ 1].times[:3]
        return time.perf_counter(), (everybody - used.times[0] - used.times[1]) / 1e7, (kernel + user - idle) / 1e7


def slept() -> float:
    """Seconds that this computer has slept since it started."""
    awake, all_time = ctypes.c_uint64(), ctypes.c_uint64()
    ctypes.WinDLL("kernel32").QueryUnbiasedInterruptTime(ctypes.byref(awake))
    ctypes.WinDLL("kernelbase").QueryInterruptTime(ctypes.byref(all_time))
    return (all_time.value - awake.value) / 1e7


def load_between(before: tuple, after: tuple) -> tuple[float, float]:
    """How many processors others kept busy, and how much of the other half of our core.

    Work in Docker and WSL is included.
    """
    return tuple(max(0.0, (after[i] - before[i]) / (after[0] - before[0])) for i in (1, 2))


def too_busy(load: tuple[float, float]) -> list[str]:
    found = []
    if load[0] > MAX_LOAD:
        found.append(f"Other programs keep {load[0]:.1f} processors busy; allowed are {MAX_LOAD}.")
    if load[1] > MAX_NEIGHBOUR:
        found.append(f"Another program keeps the other half of our core {load[1]:.0%} busy; allowed are {MAX_NEIGHBOUR:.0%}.")
    return found


# --- The state of the computer


class _Power(ctypes.Structure):
    _fields_ = [("bytes", ctypes.c_uint8 * 4), ("seconds", ctypes.c_uint32 * 2)]


def state() -> dict:
    """What must be the same before and after."""
    power = _Power()
    ctypes.WinDLL("kernel32").GetSystemPowerStatus(ctypes.byref(power))
    plan = re.search(r"([0-9a-f-]{36})\s*(?:\((.*)\))?", ask("powercfg", "/getactivescheme") or "")
    containers = None
    if shutil.which("docker") is None:
        docker = "not installed"
    elif (names := ask("docker", "ps", "--format", "{{.Names}}")) is not None:
        containers = names.split()
        docker = f"engine {ask('docker', 'version', '--format', '{{.Server.Version}}')}, {len(containers)} containers"
    else:
        docker = "engine not reachable"
    programs = {line.split('"')[1].lower() for line in (ask("tasklist", "/fo", "csv", "/nh") or "").splitlines() if '"' in line}
    return {
        "mains power": power.bytes[0] == 1,
        "power plan": f"{plan[2]} ({plan[1]})" if plan else "unknown",
        "docker": docker,
        "containers": containers or [],
        "building": sorted(BUILDERS & programs),
        "slept": round(slept()),
    }


def obstacles(now: dict) -> list[str]:
    found = []
    if not now["mains power"]:
        found.append("The computer runs on battery. Plug it in.")
    if now["containers"]:
        found.append(f"Docker containers are running: {', '.join(now['containers'])}. Ask their owner to stop them; this tool never does.")
    if now["building"]:
        found.append(f"Somebody is building outside the lock: {', '.join(now['building'])}.")
    return found


def busiest() -> str:
    """The programs that use the most processor time right now."""
    script = ("$a=@{}; Get-Process | % {$a[$_.Id]=$_.CPU}; Start-Sleep 2; Get-Process | ? {$a[$_.Id]} |"
              " % {[pscustomobject]@{n=$_.Name;c=($_.CPU-$a[$_.Id])/2}} | group n |"
              " % {[pscustomobject]@{n=$_.Name;c=($_.Group|measure c -Sum).Sum}} | sort c -Desc |"
              " select -First 3 | % {'{0} {1:n1}' -f $_.n,$_.c}")
    return ", ".join((ask("powershell", "-NoProfile", "-Command", script) or "unknown").splitlines())


def calibrate() -> float:
    """Seconds for a fixed piece of work. It tells how fast the processor is now.

    The quickest quarter of the tries: a short disturbance lengthens some of
    them, but a processor that slows down lengthens all.
    """
    times = []
    for _ in range(45):  # about 6 s; shorter, it would catch the ups and downs of single seconds
        start = time.perf_counter()
        total = 0
        for number in range(1_500_000):
            total = (total * 31 + number) & 0xFFFFFFFF
        times.append(time.perf_counter() - start)
    return sorted(times)[len(times) // 4]


def best_before(calibration: list[float], file: Path) -> dict | None:
    """The fastest calibration of earlier measurements, with its date. Remembers this one if it is faster.

    A computer can be slow for hours without any sign. Both series of one build
    slow down alike, so only this tells that a figure is too low. It has a file of
    its own, so that it survives when somebody clears the results.
    """
    version = platform.python_version()  # another Python does the fixed work at another speed
    try:
        known = json.loads(file.read_text(encoding="utf-8"))
        best = known.get(version)
    except (OSError, ValueError):
        known, best = {}, None
    if best is None or min(calibration) < best["seconds"]:
        known[version] = {"seconds": min(calibration), "date": datetime.now().isoformat(timespec="seconds")}
        file.write_text(json.dumps(known, indent=1), encoding="utf-8")
    return best


# --- The program


def describe(command: list[str]) -> dict:
    """Which build this is: source, compiler and profile."""
    program = Path(command[0])
    content = program.read_bytes()
    about = {"program": str(program), "sha256": hashlib.sha256(content).hexdigest(),
             "commit": "unknown", "changed files": [], "compiler": "unknown", "profile": "unknown", "warnings": []}
    top = None
    for file in [program, *(Path(word) for word in command[1:] if Path(word).is_file())]:
        if top := ask("git", "rev-parse", "--show-toplevel", cwd=file.resolve().parent):
            about["commit"] = ask("git", "rev-parse", "HEAD", cwd=top)
            about["commit taken from"] = str(file)
            about["changed files"] = (ask("git", "status", "--porcelain", cwd=top) or "").splitlines()
            break
    if not top:
        about["warnings"].append("The program lies outside a checkout, so its commit is unknown.")

    # Rust writes the hash of the compiler into the programs it builds.
    built_by = set(re.findall(rb"/rustc/([0-9a-f]{40})", content))
    if built_by:
        os.environ["PATH"] += os.pathsep + str(Path(os.environ.get("CARGO_HOME", Path.home() / ".cargo")) / "bin")
        here = ask("rustc", "--version", "--verbose", cwd=top) or ""
        found = re.search(r"commit-hash: (\w+)", here)
        if found and built_by == {found[1].encode()}:
            about["compiler"] = f"{here.splitlines()[0]}, {re.search(r'host: (.*)', here)[1]}"
        else:
            about["compiler"] = "rustc with hash " + ", ".join(sorted(one.decode() for one in built_by))
            about["warnings"].append("It was built by another Rust than the one installed here.")
        folder = program.resolve().parent
        folder = folder.parent if folder.name in ("deps", "examples") else folder
        about["profile"] = folder.name if "target" in folder.parts else "unknown"
        if about["profile"] == "debug":
            about["warnings"].append("This is a debug build.")
        if top:
            names = (ask("git", "ls-files", "-co", "--exclude-standard", "*.rs", "*.toml", "Cargo.lock", cwd=top) or "").splitlines()
            newer = [name for name in names if (Path(top) / name).exists() and (Path(top) / name).stat().st_mtime > program.stat().st_mtime]
            if newer:
                about["warnings"].append(f"It is older than {newer[0]}, so it may not be what the commit says. Build again.")
    return about


def run(command: list[str], metric: str | None) -> float:
    start = time.perf_counter()
    done = subprocess.run(command, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                          creationflags=subprocess.HIGH_PRIORITY_CLASS)
    seconds = time.perf_counter() - start
    output = done.stdout.decode("utf-8", "replace")
    if done.returncode:
        raise Failed(f"{command[0]} ended with code {done.returncode}:\n{output[-2000:]}")
    if seconds < SHORTEST:
        raise Failed(f"One run took {seconds:.3f} s. Give it work for at least {SHORTEST} s, better 1 s.")
    if metric is None:
        return seconds
    lines = re.findall(rf"^\s*{re.escape(metric)}\s*[:=]\s*(\S+)", output, re.M)
    try:
        value = float(lines[0]) if len(lines) == 1 else 0.0
    except ValueError:
        value = 0.0
    if not 0 < value < float("inf"):
        raise Failed(f'It must print exactly one line "{metric}: NUMBER", with a plain number above 0. Found: {lines}')
    return value


# --- What the figures say


def apart(one: float, other: float) -> float:
    """Percent that the first lies above the second."""
    return (one / other - 1) * 100


def drift(calibration: list[float]) -> float:
    return apart(max(calibration), min(calibration))


def by_chance(values: list[float]) -> float:
    """Percent that two medians of the same build differ by, in 95 of 100 cases.

    Two series can agree by luck although the single runs scatter. Then the
    difference that we saw would promise too much.
    """
    dice = random.Random(1)
    return sorted(abs(apart(median(dice.choices(values, k=RUNS)), median(dice.choices(values, k=RUNS))))
                  for _ in range(2000))[1900]


def summary(values: list[float]) -> dict:
    middle = median(values)
    return {"median": middle, "lowest": min(values), "highest": max(values),
            "spread %": (max(values) - min(values)) / middle * 100, "runs": values}


def judge(value: float, limit: float, margin: float, at_least: bool, speed: float | None) -> str:
    """Compare with a fixed limit. `speed` is that of the computer now, in percent of its best.

    The margin knows only the scatter within this measurement. Whatever slowed the
    whole of it down is not in there, and disturbances make a program slower,
    hardly ever faster. So "missed" needs more distance than "met".
    """
    ahead = value / limit if at_least else limit / value
    if ahead >= 1 + max(margin, MAX_DRIFT) / 100:
        return "met"
    if speed and ahead * max(1 + margin / 100, 1 + UNSEEN / 100, 100 / speed) < 1:
        return "missed"
    return "undecided"


def why_void(before: dict, after: dict, started: str | None, calibration: list[float], load: tuple[float, float]) -> list[str]:
    found = obstacles(after)
    if started is None:
        found.append("Docker no longer answers, so nobody knows whether a container ran.")
    elif started:
        found.append(f"A container was started meanwhile: {', '.join(sorted(set(started.split())))}.")
    found += [f"The state of {what} changed: {before[what]} before, {after[what]} after."
              for what in ("power plan", "docker") if before[what] != after[what]]
    if after["slept"] > before["slept"] + 1:
        found.append("The computer slept meanwhile.")
    if drift(calibration) > MAX_DRIFT:
        times = ", ".join(f"{seconds:.4f}" for seconds in calibration)
        found.append(f"The processor changed its speed by {drift(calibration):.1f}%; allowed are {MAX_DRIFT:.0f}%. Seconds for the fixed work: {times}.")
    return found + too_busy(load)


def measure(builds: dict[str, list[str]], metric: str | None, job: Job) -> dict:
    began = time.time()  # before the first question to Docker, so that no container slips in between
    before = state()
    quiet = job.clock()
    time.sleep(3)
    idle = load_between(quiet, job.clock())
    found = obstacles(before)
    if busy := too_busy(idle):
        found += [*busy, f"Busiest programs: {busiest()}."]
    if found:
        raise Refused("\n  ".join(found))

    about = {name: describe(command) for name, command in builds.items()}
    for command in builds.values():
        run(command, metric)  # not counted: fills caches, and lets the virus scanner finish
    # The first build runs twice. Nothing changed between its two series, so their
    # difference shows how much a difference means.
    first = next(iter(builds))
    series: dict[str, list[float]] = {name: [] for name in [*builds, "again"]}
    loads = []
    calibration = [calibrate()]
    start = job.clock()
    for turn in range(RUNS):
        if turn == RUNS // 2:  # the speed can change and change back
            calibration.append(calibrate())
        order = list(series)
        for name in order[turn % len(order):] + order[:turn % len(order)]:
            then = job.clock()
            series[name].append(run(builds[first if name == "again" else name], metric))
            loads.append(load_between(then, job.clock())[0])
    load = load_between(start, job.clock())
    calibration.append(calibrate())
    after = state()
    started = ""
    if before["docker"].startswith("engine") and "not reachable" not in before["docker"]:
        started = ask("docker", "events", "--since", f"{began:.3f}", "--until", f"{time.time():.3f}", "--filter", "type=container",
                      "--filter", "event=start", "--format", "{{.Actor.Attributes.name}}")
    result = {
        "builds": about,
        "conditions": {**before, "load of others before": round(idle[0], 2), "load of others": round(load[0], 2),
                       "other half of our core": round(load[1], 2), "processor": job.processor,
                       "highest load of others in a run": round(max(loads), 2), "calibration s": calibration,
                       "calibration drift %": drift(calibration)},
    }
    if void := why_void(before, after, started, calibration, load):
        return {**result, "void": void}  # without figures, so that nobody quotes them
    itself = abs(apart(median(series["again"]), median(series[first])))
    chance = max(by_chance(series[first] + series["again"]), *(by_chance(series[name]) for name in builds if name != first), 0)
    return {**result, "series": {name: summary(values) for name, values in series.items()},
            "difference of one build against itself %": itself, "difference expected by chance %": chance,
            "margin %": max(itself, chance)}


# --- Command line


def number(value: float) -> str:
    return f"{value:,.0f}" if value >= 10_000 else f"{value:.4g}"


def report(result: dict, unit: str, verdicts: list[str]) -> None:
    for name, about in result["builds"].items():
        changed = f", {len(about['changed files'])} changed files" if about["changed files"] else ", clean"
        print(f"{name:9} {about['program']}\n          commit {about['commit'][:12]}{'' if about['commit'] == 'unknown' else changed}; {about['compiler']}; profile {about['profile']}")
        for warning in about["warnings"]:
            print(f"          WARNING: {warning}")
    now = result["conditions"]
    print(f"Computer  {result['computer']}\n          {now['power plan']}; Docker: {now['docker']}; others kept {now['load of others']} processors busy and the other half of our core {now['other half of our core']:.0%}; "
          f"calibration {now['calibration s'][0]:.4f} s, drift {now['calibration drift %']:.1f}%")
    if best := now["best calibration before"]:
        print(f"          speed now {now['speed, % of best']:.0f}% of the best before, {best['seconds']:.4f} s on {best['date']}")
    else:
        print("          speed now against its best: unknown, there is no earlier calibration. No limit can be called missed.")
    if "void" in result:
        print("\nVOID, no figures:\n  " + "\n  ".join(result["void"]))
        return
    print(f"\n{unit:>20} {'median of ' + str(RUNS):>14} {'lowest':>12} {'highest':>12} {'spread':>7}")
    for name, one in result["series"].items():
        print(f"{name:>20} {number(one['median']):>14} {number(one['lowest']):>12} {number(one['highest']):>12} {one['spread %']:6.1f}%")
    print(f"\nOne build against itself: {result['difference of one build against itself %']:.2f}% (target: below 2%); "
          f"by chance up to {result['difference expected by chance %']:.2f}%.")
    print("\n".join(verdicts))
    print("Advisory: this computer is not the reference machine.")


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--metric", metavar="NAME", help='use the number the program prints as "NAME: 123"')
    parser.add_argument("--old", metavar="PROGRAM", help="compare with this older build; it gets the same arguments")
    parser.add_argument("--at-least", metavar="LIMIT", type=float, action="append", default=[], help="judge a speed against a limit; may be repeated")
    parser.add_argument("--at-most", metavar="LIMIT", type=float, action="append", default=[], help="the same for a time")
    parser.add_argument("--wait", metavar="MINUTES", type=float, default=PATIENCE / 60, help="for others to finish building (default: 8)")
    parser.add_argument("command", nargs=argparse.REMAINDER, metavar="PROGRAM ...")
    asked = parser.parse_args()
    if os.name != "nt":
        parser.error("speed is measured natively on Windows only")
    words = asked.command[1:] if asked.command[:1] == ["--"] else asked.command
    if not words:
        parser.error("which program?")
    if any(limit <= 0 for limit in asked.at_least + asked.at_most):
        parser.error("a limit must be above 0")
    builds = {}
    for name, program in (("old", asked.old), ("new" if asked.old else "build", words[0])):
        if program:
            if not (found := shutil.which(program)):
                parser.error(f"{program} is not a program. Build it first.")
            if Path(found).stem.lower() in ("cargo", "rustc"):
                parser.error("build first, then measure the program in target/release itself. Otherwise the time of cargo counts too.")
            builds[name] = [str(Path(found).resolve()), *words[1:]]

    try:
        with machine(f"measuring {Path(words[0]).name}", alone=True, patience=asked.wait * 60):
            result = measure(builds, asked.metric, Job())
    except (Busy, Refused) as reason:
        print(f"REFUSED:\n  {reason}", file=sys.stderr)
        return NOT_RUN
    except Failed as reason:
        print(f"NOT MEASURED: {reason}", file=sys.stderr)
        return 1

    calibration = result["conditions"]["calibration s"]
    best = best_before(calibration, FOLDER / "best-calibration.json")
    speed = best and round(best["seconds"] / median(calibration) * 100, 1)
    result["conditions"].update({"best calibration before": best, "speed, % of best": speed})
    unit = asked.metric or "seconds"
    verdicts = []
    if "void" not in result:
        margin, last = result["margin %"], result["series"][list(builds)[-1]]["median"]
        if asked.old:
            change = apart(last, result["series"]["old"]["median"])
            verdicts.append(f"New against old: {change:+.2f}% {unit}" + (", undecided" if abs(change) <= margin else ""))
        for limits, at_least in ((asked.at_least, True), (asked.at_most, False)):
            verdicts += [f"{'At least' if at_least else 'At most'} {number(limit)} {unit}: {judge(last, limit, margin, at_least, speed)}" for limit in limits]
        if asked.old:
            verdicts.append(f"Undecided between builds: within {margin:.2f}%, the difference that one build can show against itself.")
        if asked.at_least or asked.at_most:
            verdicts.append("Undecided at a limit: not passed by a safe distance, but other programs may have cost what is missing.")
    folder = FOLDER / "measurements"
    folder.mkdir(exist_ok=True)
    version = platform.version()
    result = {"date": datetime.now().astimezone().isoformat(timespec="seconds"),
              "computer": f"{os.environ.get('PROCESSOR_IDENTIFIER', 'unknown')}, {os.cpu_count()} processors, Windows {version}",
              "tool": hashlib.sha256(Path(__file__).read_bytes()).hexdigest()[:12], "python": platform.python_version(), "command": words, "unit": unit, "verdicts": verdicts, **result}
    report(result, unit, verdicts)
    file = folder / f"{datetime.now():%Y-%m-%d_%H%M%S}_{re.sub(r'[^A-Za-z0-9-]', '-', Path(words[0]).stem)}.json"
    file.write_text(json.dumps(result, indent=1, ensure_ascii=False), encoding="utf-8")
    print(f"Saved in {file}")
    return VOID if "void" in result else 0


if __name__ == "__main__":
    sys.exit(main())
