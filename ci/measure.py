"""Run a benchmark of criterion or pytest-benchmark, or refuse if its figures could not be trusted.

    python ci/measure.py -- target/release/build/cardshark-bench/.../leduc-....exe --bench
    python ci/measure.py -- PYTHON -m pytest FILE

Those two time, repeat and calculate. This watches the computer, which they do
not: it takes the machine for itself, keeps one processor, and shows what the
benchmark printed only if nothing disturbed it. Windows only.

Exit codes: 0 measured, 1 the benchmark failed or missed its limit, 2 wrong use, 3 refused, 4 void.
"""

import argparse
import ctypes
import hashlib
import json
import os
import platform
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
from check import CLIPPY  # noqa: E402
from machine_lock import FOLDER, NOT_RUN, PATIENCE, Busy, machine  # noqa: E402

ROOT = Path(__file__).resolve().parent.parent
os.environ["PATH"] += os.pathsep + str(Path(os.environ.get("CARGO_HOME", Path.home() / ".cargo")) / "bin")
MAX_LOAD = 3.0  # processors that other programs may keep busy
MAX_NEIGHBOUR = 0.3  # how busy others may keep the other half of our core; a full one costs us about a quarter
MAX_DRIFT = 3.0  # percent between the calibration before and the one after
STARTING = 5.0  # seconds in which all processes of a benchmark should have begun
BUILDERS = {"cargo.exe", "rustc.exe", "clippy-driver.exe", "link.exe", "cl.exe"}
VOID = 4
# What a figure looks like. Without one, criterion was started without --bench, or pytest found no benchmark.
FIGURE = re.compile(r"bench: +[\d,]+ ns/iter|time: +\[|^-+ benchmark.*: \d+ tests", re.M)
BINDING = "binding: sha256"  # python/benches/conftest.py says so, once it has checked the binding


class Refused(Exception):
    """No measurement under these conditions."""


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
        self.windows.GetCurrentProcess.restype = self.windows.OpenProcess.restype = ctypes.c_void_p
        self.handle = ctypes.c_void_p(self.windows.CreateJobObjectW(None, None))
        self.processor = max(os.cpu_count() - 4, 0)  # one half of the last core but one
        limits = _Limits(flags=0x2000 | 0x10, affinity=1 << self.processor)  # end with us; one processor
        us = ctypes.c_void_p(self.windows.GetCurrentProcess())
        if not (self.windows.SetInformationJobObject(self.handle, 9, ctypes.byref(limits), ctypes.sizeof(limits))
                and self.windows.AssignProcessToJobObject(self.handle, us)
                and self.windows.SetPriorityClass(us, subprocess.HIGH_PRIORITY_CLASS)):
            raise ctypes.WinError(ctypes.get_last_error())

    def run(self, command: list[str]) -> tuple[int, str, bool]:
        """Exit code, output, and whether a part of it had no high priority after the start.

        Children do not inherit a high priority, and a job may ask for it only as
        administrator. So we look often while the benchmark starts and seldom
        later. Python in an environment is already the child of a child.
        """
        process = subprocess.Popen(command, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
        start, started, late = time.monotonic(), False, False
        while True:
            try:
                output, _ = process.communicate(timeout=5 if started else 0.1)
                return process.returncode, output.decode("utf-8", "replace").replace("\r\n", "\n"), late
            except subprocess.TimeoutExpired:
                started = time.monotonic() - start > STARTING
                late = (self.raise_all() and started) or late

    def raise_all(self) -> bool:
        """Gives high priority to all that we started. Was there one without it?"""
        ids = (ctypes.c_size_t * 65)()  # two counts of 32 bits, then the processes
        self.windows.QueryInformationJobObject(self.handle, 3, ctypes.byref(ids), ctypes.sizeof(ids), None)
        found = False
        for one in ids[1:(ids[0] >> 32) + 1]:
            if handle := ctypes.c_void_p(self.windows.OpenProcess(0x1200, False, ctypes.c_uint32(one))):
                if self.windows.GetPriorityClass(handle) != subprocess.HIGH_PRIORITY_CLASS:
                    found = True
                    self.windows.SetPriorityClass(handle, subprocess.HIGH_PRIORITY_CLASS)
                self.windows.CloseHandle(handle)
        return found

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

    A computer can be slow for hours without any sign. A benchmark slows down with
    it, so only this tells that a figure is too low. It has a file of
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


def describe(program: Path) -> dict:
    """Which build this is: source, compiler and profile. Whether it belongs to that source, others check."""
    content, folder = program.read_bytes(), program.resolve().parent
    here = ask("rustc", "--version", "--verbose") or ""
    ours = (re.findall(r"commit-hash: (\w+)", here) or ["unknown"])[0].encode()
    built_by = set(re.findall(rb"/rustc/([0-9a-f]{40})", content))  # Rust writes the hash of the compiler into its programs
    return {"program": str(program), "sha256": hashlib.sha256(content).hexdigest(),
            "commit": ask("git", "rev-parse", "HEAD", cwd=folder) or "unknown",
            "changed files": (ask("git", "status", "--porcelain", cwd=ask("git", "rev-parse", "--show-toplevel", cwd=folder)) or "").splitlines(),
            "compiler": here.splitlines()[0] if built_by == {ours} else "another Rust" if built_by else "unknown",
            "profile": next((one.name for one in program.resolve().parents if one.name in ("debug", "release")), "unknown")}


def wrong_program(program: Path) -> str | None:
    """Why this is not a benchmark of this checkout as it is now. Only Cargo knows: sources, settings and compiler all count."""
    if program.stem.lower() in ("python", "python3"):
        return None  # the hook in python/benches checks the binding
    for words in (["clippy", "--all-targets"], ["bench", "--no-run", "--message-format=json"]):
        done = subprocess.run(["cargo", *words, "--locked", "-p", "cardshark-bench", *(["--", *CLIPPY] if words[0] == "clippy" else [])],
                              cwd=ROOT, capture_output=True, text=True, encoding="utf-8")
        if done.returncode:
            return f"cargo {words[0]} refuses the benchmarks:\n{done.stderr[-2000:]}"
    built = {Path(one["executable"]): one["fresh"] for one in map(json.loads, done.stdout.splitlines()) if one.get("executable")}
    if program not in built:
        return f"Only what Cargo builds from this checkout now, for release, can be measured: {', '.join(map(str, built))}"
    return None if built[program] else "It did not belong to the present source, settings or compiler. Cargo has just built it again; start once more."


# --- The measurement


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
    drift = (max(calibration) / min(calibration) - 1) * 100
    if drift > MAX_DRIFT:
        times = ", ".join(f"{seconds:.4f}" for seconds in calibration)
        found.append(f"The processor changed its speed by {drift:.1f}%; allowed are {MAX_DRIFT:.0f}%. Seconds for the fixed work: {times}.")
    return found + too_busy(load)


def measure(command: list[str], job: Job) -> dict:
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

    about = describe(Path(command[0]))
    calibration = [calibrate()]
    start = job.clock()
    code, output, late = job.run(command)
    load = load_between(start, job.clock())
    calibration.append(calibrate())
    after = state()
    started = ""
    if before["docker"].startswith("engine") and "not reachable" not in before["docker"]:
        started = ask("docker", "events", "--since", f"{began:.3f}", "--until", f"{time.time():.3f}", "--filter", "type=container",
                      "--filter", "event=start", "--format", "{{.Actor.Attributes.name}}")
    result = {"program": about, "conditions": {
        **before, "load of others before": round(idle[0], 2), "load of others": round(load[0], 2),
        "other half of our core": round(load[1], 2), "processor": job.processor, "calibration s": calibration}}
    void = why_void(before, after, started, calibration, load)
    if late:
        void.append("A part of the benchmark ran without high priority.")
    if void:
        return {**result, "void": void}  # without figures, so that nobody quotes them
    return {**result, "exit code": code, "output": output}


def without_names(result: dict) -> dict:
    """Results are passed on. They must not name the user or the computer, and folders do."""
    text = json.dumps(result, ensure_ascii=False).replace("\\\\", "/")
    for name, instead in ((str(Path.home()), "~"), (platform.node(), "COMPUTER")):
        text = re.sub(re.escape(name.replace("\\", "/")), instead, text, flags=re.I)
    return json.loads(text)


def report(result: dict) -> int:
    about, now = result["program"], result["conditions"]
    changed = f"{len(about['changed files'])} changed files" if about["changed files"] else "clean"
    print(f"Program   {about['program']}\n          commit {about['commit'][:12]}, {changed}; {about['compiler']}; profile {about['profile']}")
    print(f"Computer  {result['computer']}\n          {now['power plan']}; Docker: {now['docker']}; others kept {now['load of others']} processors busy and the other half of our core {now['other half of our core']:.0%}")
    if best := now["best calibration before"]:
        print(f"          speed now {now['speed, % of best']:.0f}% of the best before, on {best['date']}")
    if "void" in result:
        print("\nVOID, no figures:\n  " + "\n  ".join(result["void"]))
        return VOID
    print(f"\n{result['output'].strip()}\n")
    if not FIGURE.search(result["output"]):
        print("NOT MEASURED: it printed no figure. A program of criterion needs the word --bench.")
        return 1
    if "python" in Path(about["program"]).stem.lower() and BINDING not in result["output"]:
        print("NOT MEASURED: nobody checked which binding this was. Benchmarks belong into python/benches.")
        return 1
    if result["exit code"]:
        print(f"FAILED: the benchmark ended with code {result['exit code']}.")
        return 1
    print("Advisory: this computer is not the reference machine.")
    return 0


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--wait", metavar="MINUTES", type=float, default=PATIENCE / 60, help="for others to finish building (default: 8)")
    parser.add_argument("command", nargs=argparse.REMAINDER, metavar="-- PROGRAM ...")
    asked = parser.parse_args()
    if os.name != "nt":
        parser.error("speed is measured natively on Windows only")
    words = asked.command[1:] if asked.command[:1] == ["--"] else asked.command
    if not words or not (found := shutil.which(words[0])):
        parser.error(f"{words[0] if words else 'nothing'} is not a program. Build it first.")
    if Path(found).stem.lower() in ("cargo", "rustc"):
        parser.error("build first, with cargo bench --no-run. Then measure the program that it names.")
    command = [str(Path(found).absolute()), *words[1:]]  # not resolve(): Python knows its environment by this path

    try:
        with machine(f"checking {Path(found).name}", patience=asked.wait * 60):
            if wrong := wrong_program(Path(command[0])):
                raise Refused(wrong)
        with machine(f"measuring {Path(found).name}", alone=True, patience=asked.wait * 60):
            result = measure(command, Job())
    except (Busy, Refused) as reason:
        print(f"REFUSED:\n  {reason}", file=sys.stderr)
        return NOT_RUN

    calibration = result["conditions"]["calibration s"]
    best = best_before(calibration, FOLDER / "best-calibration.json")
    result["conditions"].update({"best calibration before": best, "speed, % of best": best and round(best["seconds"] / median(calibration) * 100, 1)})
    now = datetime.now().astimezone()
    result = without_names({
        "date": now.isoformat(timespec="seconds"),
        "computer": f"{os.environ.get('PROCESSOR_IDENTIFIER', 'unknown')}, {os.cpu_count()} processors, Windows {platform.version()}",
        "tool": hashlib.sha256(Path(__file__).read_bytes()).hexdigest()[:12], "python": platform.python_version(), "command": command, **result})
    code = report(result)
    folder = FOLDER / "measurements"
    folder.mkdir(exist_ok=True)
    file = folder / f"{now:%Y-%m-%d_%H%M%S}_{re.sub(r'[^A-Za-z0-9-]', '-', Path(found).stem)}.json"
    file.write_text(json.dumps(result, indent=1, ensure_ascii=False), encoding="utf-8")
    print(f"Saved in {file}")
    return code


if __name__ == "__main__":
    sys.exit(main())
