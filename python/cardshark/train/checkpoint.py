"""The checkpoint of a run: one file, written beside the old one and then put in its place.

With the seed in it, it gives away every hand of the run. For training only.
"""

import contextlib
import hashlib
import io
import json
import os
import platform
import time
from pathlib import Path

import numpy as np

from cardshark import _native
from cardshark.train.collect import a_or_an

FORMAT = 1  # another number whenever something below or in `Trainer._save` changes
FILE = "checkpoint.npz"
NEW = FILE + ".new"


def pack(value, place, arrays, numbers=None):
    """`value` as JSON can hold it. Arrays and NumPy scalars go into `arrays`; what contains others says
    its kind, so that all comes back with its type. That is why a subclass is refused."""
    if numbers is None:  # by `id`, which no other array can take over while `arrays` keeps its own alive
        numbers = {id(array): i for i, array in enumerate(arrays)}
    kind = type(value)
    if value is None or kind in (bool, int, float, str):
        return value
    if (kind is np.ndarray or isinstance(value, np.generic)) and value.dtype.kind in "biufc":
        array = np.asarray(value)  # an array stays the same object
        if id(array) not in numbers:  # one that stands twice is stored once, and comes back as one
            numbers[id(array)] = len(arrays)
            arrays.append(array)
        return ["array" if kind is np.ndarray else "scalar", numbers[id(array)]]
    if kind is dict:
        for key in value:
            if type(key) not in (str, int):
                raise ValueError(f"{place} has the key {key!r}, but in a checkpoint a key must be text or a whole number")
        return ["dict", [[key, pack(item, _at(place, key), arrays, numbers)] for key, item in value.items()]]
    if kind in (list, tuple):
        return [kind.__name__, [pack(item, _at(place, i), arrays, numbers) for i, item in enumerate(value)]]
    what = f"an array of {value.dtype}" if kind is np.ndarray else a_or_an(value)
    raise ValueError(f"{place} is {what}, but a checkpoint holds only NumPy arrays, numbers, text, None, and lists, "
                     "tuples and dicts of them. Turn it into an array, and back in load_state_dict")


def unpack(tree, arrays):
    """What was packed. It holds `arrays` themselves: hand over copies if somebody may change them."""
    if not isinstance(tree, list):
        return tree
    kind, content = tree
    if kind == "array":
        return arrays[content]
    if kind == "scalar":
        return arrays[content][()]
    if kind == "dict":
        return {key: unpack(item, arrays) for key, item in content}
    return {"list": list, "tuple": tuple}[kind](unpack(item, arrays) for item in content)


def pack_state(learner):
    """The learner's `state_dict()` as a tree and its arrays."""
    state, arrays = learner.state_dict(), []
    if type(state) is not dict:
        raise ValueError(f"state_dict() returned {a_or_an(state)}, but must return a dict")
    return pack(state, "state_dict()", arrays), arrays


def difference(saved, now, place="state_dict()"):
    """Where two packed states differ first, or None. Types, shapes and bytes count, the order of keys
    does not. Numbers are compared as they are written: nan equals nan, and 1 is not 1.0."""
    (one, ones), (other, others) = saved, now
    if not (isinstance(one, list) and isinstance(other, list) and one[0] == other[0]):
        return None if json.dumps(one) == json.dumps(other) else place
    if one[0] in ("array", "scalar"):
        a, b = ones[one[1]], others[other[1]]
        return None if (a.dtype, a.shape, a.tobytes()) == (b.dtype, b.shape, b.tobytes()) else place
    one, other = (dict(items if kind == "dict" else enumerate(items)) for kind, items in (one, other))
    for key in one | other:
        there = _at(place, key)
        if key not in one or key not in other:
            return there
        if found := difference((one[key], ones), (other[key], others), there):
            return found
    return None


def _at(place, key):
    return f"{place}[{json.dumps(key, ensure_ascii=False)}]"


def fingerprint(rows) -> str:
    """What the tables show, as one number, to see later whether they were rebuilt alike."""
    digest = hashlib.sha256()
    for name in ("observation", "action_mask", "current_player", "game_number"):
        column = rows[name]
        digest.update(repr((name, column.dtype.str, column.shape)).encode() + column.tobytes())
    return digest.hexdigest()


def processor() -> str:
    """The name of the processor. On Linux, Python itself often knows only its kind."""
    with contextlib.suppress(OSError), open("/proc/cpuinfo", encoding="utf-8", errors="replace") as lines:
        for line in lines:
            if line.startswith("model name"):
                return line.partition(":")[2].strip()
    return platform.processor() or platform.machine()


class Folder:
    """Where the checkpoint of one run lies. `shown` is how texts name it, ready to be copied into code."""

    def __init__(self, folder):
        self.path, self.shown = Path(folder).absolute(), f'"{Path(folder).as_posix()}"'

    def claim(self):
        """For a new run: the folder is new, or empty, or holds only a first save that was cut off."""
        self.path.mkdir(parents=True, exist_ok=True)
        names = {file.name for file in self.path.iterdir()} - {NEW}
        if FILE in names:
            raise ValueError(f"checkpoint_dir is {self.shown}, which already holds a run. Go on with "
                             f"Trainer.resume({self.shown}, learner), or name a new folder")
        if names:
            raise ValueError(f"checkpoint_dir is {self.shown}, which is not empty. Name a new or an empty folder")

    def holds_run(self) -> bool:
        return (self.path / FILE).exists()

    def write(self, content, arrays):
        """Replace the checkpoint. Whatever happens meanwhile, a whole one is there: the old or the new."""
        content = {"format": FORMAT, "cardshark": _native.__version__} | content
        text = np.frombuffer(json.dumps(content).encode(), np.uint8)
        try:
            with open(self.path / NEW, "wb") as file:
                np.savez(file, text=text, **{str(i): array for i, array in enumerate(arrays)})
                file.flush()
                os.fsync(file.fileno())
            self._replace()
        finally:
            with contextlib.suppress(OSError):  # it is gone after the replacing; no error of ours hides another
                (self.path / NEW).unlink()

    def _replace(self):
        for tries_left in reversed(range(11)):
            try:
                return os.replace(self.path / NEW, self.path / FILE)
            except PermissionError:  # Windows, while somebody reads the old file, such as a virus scanner
                if not tries_left:
                    raise
                time.sleep(0.1)

    def read(self, parse):
        """What `parse` makes of the content and the arrays. If it fails, the file is damaged."""
        try:
            data = (self.path / FILE).read_bytes()  # an error in here is one of the disk, not of the content
        except (FileNotFoundError, NotADirectoryError):
            raise ValueError(f"{self.shown} holds no checkpoint. It must be a folder that a Trainer was given as "
                             "checkpoint_dir") from None
        try:
            with np.load(io.BytesIO(data), allow_pickle=False) as parts:
                arrays = {name: parts[name] for name in parts.files}
            content = json.loads(arrays.pop("text").tobytes())
            number, version = content["format"], content["cardshark"]  # every later format keeps these two here
            found = parse(content, [arrays[str(i)] for i in range(len(arrays))]) if number == FORMAT else None
        except MemoryError:
            raise
        except Exception:  # whatever a damaged file leads to
            problem = (f"the checkpoint in {self.shown} is damaged, so the run cannot go on from it. Start a new run "
                       "in another folder")
        else:
            if number == FORMAT:
                return found
            problem = (f"the checkpoint in {self.shown} has format {number}, but this version of cardshark reads "
                       f"format {FORMAT}. Use the version that wrote it: cardshark {version}")
        # Outside of `except`: the first error would stay in __context__, and it holds the whole file.
        raise ValueError(problem)
