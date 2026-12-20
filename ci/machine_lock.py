"""Keep measuring and other heavy work apart, on this whole computer.

Any number of builds and tests may run at once, but a measurement runs alone.
Put this in front of heavy work that does not go through ci/check.py or
ci/container.py, which do it themselves:

    python ci/machine_lock.py cargo build --release

Windows itself holds the lock for a running program. It lasts exactly as long as
that program lives, so nobody has to clean up after a crash. Only Windows is
covered, because only there do we measure.
"""

import ctypes
import os
import re
import subprocess
import sys
import time
from contextlib import contextmanager
from pathlib import Path

# One place for all checkouts. It must not depend on the checkout or on TEMP.
FOLDER = Path(os.environ.get("ProgramData", "C:/ProgramData")) / "cardshark"
PATIENCE = 8 * 60  # seconds; shorter than the 10 minutes an agent's command may take
NOT_RUN = 3  # exit code: nothing was wrong, but nothing was done either
HELD = "CARDSHARK_MACHINE_LOCK"  # tells programs started under the lock that they have it

# Two locks in one file. Whoever wants to measure keeps the door shut while
# waiting, so that a stream of new builds cannot hold the measurement up for ever.
DOOR, ROOM = 0, 1


class Busy(Exception):
    """The lock could not be had. The text says who has it."""


class _Place(ctypes.Structure):
    _fields_ = [("internal", ctypes.c_void_p * 2), ("offset", ctypes.c_uint32 * 2), ("event", ctypes.c_void_p)]


def _call(name: str, file: int, place: int, *flags: int) -> bool:
    import msvcrt

    function = getattr(ctypes.WinDLL("kernel32", use_last_error=True), name)
    handle = ctypes.c_void_p(msvcrt.get_osfhandle(file))
    if function(handle, *flags, 0, 1, 0, ctypes.byref(_Place(offset=(place, 0)))):
        return True
    if ctypes.get_last_error() != 33:  # 33: somebody else has it
        raise ctypes.WinError(ctypes.get_last_error())
    return False


def holders() -> list[str]:
    found = []
    for note in FOLDER.glob("holder *"):
        try:
            found.append(f"{note.name[7:]}, since {time.strftime('%H:%M:%S', time.localtime(note.stat().st_mtime))}")
        except OSError:
            pass  # it has just finished
    return found


def _wait(file: int, place: int, alone: bool, until: float) -> None:
    told = False
    while not _call("LockFileEx", file, place, 1 | (2 if alone else 0)):
        names = "; ".join(holders()) or "somebody who waits to measure"
        if time.monotonic() > until:
            raise Busy(f"This computer is still taken by: {names}. Try again later.")
        if not told:
            print(f"Waiting for: {names}", file=sys.stderr, flush=True)
            told = True
        time.sleep(0.2)


@contextmanager
def machine(what: str, alone: bool = False, patience: float = PATIENCE):
    """Hold the computer for `what`: together with others, or alone to measure."""
    held = os.environ.get(HELD)
    if alone and held == "shared":
        raise Busy("This runs inside heavy work that holds the lock already. Measure outside of it.")
    if os.name != "nt" or held:
        yield
        return
    FOLDER.mkdir(parents=True, exist_ok=True)
    until = time.monotonic() + patience
    file = os.open(FOLDER / "lock", os.O_RDWR | os.O_CREAT)
    note = None
    try:
        _wait(file, DOOR, alone, until)
        _wait(file, ROOM, alone, until)
        if not alone:
            _call("UnlockFileEx", file, DOOR)
        # Only the name of this file is read. Windows deletes it with its owner.
        name = re.sub(r"[^\w .,-]", "_", f"holder {what}, process {os.getpid()}")
        note = os.open(FOLDER / name, os.O_RDWR | os.O_CREAT | os.O_TEMPORARY)
        os.environ[HELD] = "alone" if alone else "shared"
        yield
    finally:
        os.environ.pop(HELD, None)
        if note is not None:
            os.close(note)
        os.close(file)  # gives both locks back


def together(what: str, work) -> int:
    """Do heavy work while nobody measures."""
    try:
        with machine(what):
            return work()
    except Busy as reason:
        print(f"NOT RUN: {reason}", file=sys.stderr)
        return NOT_RUN


if __name__ == "__main__":
    if not sys.argv[1:]:
        sys.exit(__doc__)
    words = " ".join(Path(word).name for word in sys.argv[1:4])[:60]
    sys.exit(together(f"{words} in {Path.cwd().name}", lambda: subprocess.run(sys.argv[1:]).returncode))
