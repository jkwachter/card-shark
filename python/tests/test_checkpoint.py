"""A run that saves itself and goes on later: equal bit for bit, and refused by name where it cannot be."""

import hashlib
import importlib.util
import json
import os
import pickle
import shutil
import subprocess
import sys
from pathlib import Path

import numpy as np
import pytest

from cardshark import ExploitabilityAtMost, LinearPolicy, StepLimit, Trainer
from cardshark.train import checkpoint, trainer
from cardshark.train.checkpoint import FILE, NEW, difference, pack, pack_state, unpack

SETTINGS = {"num_envs": 16, "steps_per_env": 5, "updates_per_look": 1, "seed": 987_654_321}
STEPS = 16 * 5
KUHN, KUHN3, LEDUC = ("kuhn", None), ("kuhn", {"players": 3, "ranks": 4}), ("leduc", None)


class Full:
    """Has all that can get lost: chance in `update`, arrays changed in place, whole numbers as keys, a scalar
    of NumPy. `seen` holds a hash of each batch."""

    def __init__(self):
        self.seen = []

    def on_start(self, context):
        self.context, self.rate, self.rng = context, np.float32(0.5), np.random.default_rng(3)
        self.weights = np.zeros((context.spec.observation_spec.shape[0], context.spec.action_spec.num_actions))
        self.slots = {0: np.zeros_like(self.weights), 1: [0, None, (True, "x")]}

    def observe(self, batch):
        self.batch = batch
        self.seen.append(hashlib.sha256(b"".join(value.tobytes() for value in vars(batch).values())).hexdigest())

    def update(self):
        b, use = self.batch, self.batch.finished
        gain = b.observation[use].T @ (np.eye(self.weights.shape[1])[b.action[use]] * b.returns[use][:, None]) / 50
        self.slots[0] *= 0.9
        self.slots[0] += gain + self.rng.normal(size=gain.shape) / 10
        self.weights += self.rate * self.slots[0]
        self.slots[1][0] += 1
        self.rate *= np.float32(0.99)
        return {"gain": gain.sum(), "none": np.nan}

    def policy(self):
        return LinearPolicy(self.weights)

    def state_dict(self):
        return {"weights": self.weights, "slots": self.slots, "rate": self.rate, "rng": self.rng.bit_generator.state}

    def load_state_dict(self, state):
        self.rng.bit_generator.state = state.pop("rng")
        vars(self).update(state)


class Forgets(Full):
    """Hides its momentum in itself."""

    def state_dict(self):
        return super().state_dict() | {"slots": None}

    def load_state_dict(self, state):
        super().load_state_dict(state | {"slots": self.slots})


ELSEWHERE = {}


class Elsewhere(Forgets):
    """Hides its momentum in its module, where only a new process misses it."""

    def on_start(self, context):
        super().on_start(context)
        self.slots = ELSEWHERE.setdefault("slots", self.slots)


def train(learner, folder, game=KUHN, looks=4, **settings):
    settings.setdefault("stop", StepLimit(STEPS * looks))
    return Trainer(learner, *game, checkpoint_dir=folder, **SETTINGS | settings)


def ends(trainer_, learner):
    """All that must be equal at the end of a run, however often it paused."""
    result = trainer_.run()
    state, arrays = pack_state(learner)
    return (learner.seen, repr(result.stopped_by), result.policy.weights.tobytes(), json.dumps(state),
            [array.tobytes() for array in arrays], result.seed, [repr(look).split("seconds")[0] for look in result.looks],
            [repr(look.figures) + repr(look.metrics) for look in result.looks])


def later(whole, updates):
    return whole[0][updates:], *whole[1:]


def saved(folder):
    with np.load(folder / FILE) as parts:
        return {name: parts[name] for name in parts.files}


def change(folder, how, parts=None):
    """Rewrite the file, or `parts` of it, as `how` changes the content. `run` is unpacked for that."""
    parts = dict(parts or saved(folder))
    content = json.loads(parts.pop("text").tobytes())
    content["run"] = unpack(content["run"], [])
    how(content)
    if "run" in content:
        content["run"] = pack(content["run"], "run", [])
    np.savez(folder / FILE, text=np.frombuffer(json.dumps(content).encode(), np.uint8), **parts)


@pytest.fixture(scope="module")
def once(tmp_path_factory):
    folder, whole = tmp_path_factory.mktemp("once") / "run", Full()
    run = train(Full(), folder)
    run._on_evaluate = lambda look: look.number == 3 and (_ for _ in ()).throw(KeyboardInterrupt)
    with pytest.raises(KeyboardInterrupt):
        run.run()
    return folder, ends(train(whole, None), whole)


@pytest.fixture
def paused(once, tmp_path):
    """A run of Kuhn that was interrupted after look 2, and the end of the same run without a pause."""
    return Path(shutil.copytree(once[0], tmp_path / "run")), once[1]


@pytest.fixture
def unsaved(monkeypatch):
    """Call it, and no run writes any more: a file takes 5 ms, and not every test looks at it."""
    return lambda: monkeypatch.setattr(checkpoint.Folder, "write", lambda *_given: None)


@pytest.mark.parametrize("game, every, looks, figures", [(KUHN, 1, 5, True), (KUHN3, 1, 5, False), (LEDUC, 2, 3, False)])
def test_a_run_resumed_at_any_look_ends_like_one_that_never_stopped(tmp_path, unsaved, game, every, looks, figures):
    rule = StepLimit(STEPS * looks * every)
    rule = ExploitabilityAtMost(1e-9) | rule if figures else rule
    settings = {"game": game, "stop": rule, "updates_per_look": every}
    learner, saving = Full(), Full()
    whole = ends(train(learner, None, **settings), learner)
    run = train(saving, tmp_path / "run", **settings)
    # The save of a look comes after this call, so it finds the one of the look before.
    run._on_evaluate = lambda look: look.number and shutil.copytree(tmp_path / "run", tmp_path / str(look.number - 1))
    assert ends(run, saving) == whole  # saving changes nothing
    shutil.copytree(tmp_path / "run", tmp_path / str(looks))
    unsaved()
    for number in range(looks + 1):
        games = json.loads(saved(tmp_path / str(number))["text"].tobytes())["unfinished"]["actions"]
        assert any(games) == (number > 0)
        learner = Full()
        resumed = Trainer.resume(tmp_path / str(number), learner)
        assert len(resumed.looks) == number + 1 and resumed.seed == SETTINGS["seed"]
        assert ends(resumed, learner) == later(whole, number * every)
        assert [part["first_look"] for part in resumed._segments] == [0, number + 1]


def test_in_a_new_process_too_and_hidden_state_is_seen(paused, tmp_path):
    (folder, whole), rule = paused, StepLimit(STEPS * 4)
    for kind in (Forgets, Elsewhere):
        ELSEWHERE.clear()
        learner = kind()
        end = ends(train(learner, None), learner)
        ELSEWHERE.clear()
        train(kind(), tmp_path / kind.__name__, looks=2).run()
        learner = kind()
        hidden = ends(Trainer.resume(tmp_path / kind.__name__, learner, stop=rule), learner) == later(end, 2)
        assert hidden == (kind is Elsewhere)  # only a new process sees what lies in a module
    good, bad = in_new_processes([("Full", folder, 4), ("Elsewhere", tmp_path / "Elsewhere", 4)])
    assert good == digest(later(whole, 2)) and len(bad) == 64 and bad != digest(later(end, 2))


def digest(end):
    return hashlib.sha256(repr(end).encode()).hexdigest()


def in_new_processes(runs):
    """The digest of each run's end: (name of the learner, folder, updates in all). They run at the same time."""
    code = ("import sys, importlib.util as u; s = u.spec_from_file_location('own', sys.argv[1]); m = u.module_from_spec(s); "
            "s.loader.exec_module(m); learner, rule = getattr(m, sys.argv[2])(), m.StepLimit(m.STEPS * int(sys.argv[4])); "
            "print(m.digest(m.ends(m.Trainer.resume(sys.argv[3], learner, stop=rule), learner)))")
    started = [subprocess.Popen([sys.executable, "-c", code, __file__, *map(str, words)], stdout=subprocess.PIPE, text=True)
               for words in runs]
    return [one.communicate()[0].strip() for one in started]


def without(*names):
    def cut(content):
        for name in names[:-1]:
            content = content[name]
        del content[names[-1]]
    return cut


def test_a_checkpoint_without_any_one_of_its_fields_is_damaged(paused):
    folder, _ = paused
    parts = saved(folder)
    content = json.loads(parts["text"].tobytes())
    run = unpack(content["run"], [])
    fields = [(name,) for name in content] + [("run", name) for name in run]
    fields += [("run", "settings", name) for name in run["settings"]] + [("run", "segments", 0, name) for name in run["segments"][0]]
    fields += [("run", "looks", -1, name) for name in run["looks"][-1] if name != "games"]  # None anyway
    assert len(fields) == 5 + 5 + 6 + 7 + 6
    for field in fields:
        change(folder, without(*field), parts)
        with pytest.raises(ValueError, match="is damaged, so the run cannot go on from it"):
            Trainer.resume(folder, Full())


REBUILT = "cannot be rebuilt: this version of cardshark plays kuhn differently. Use the version that wrote it: cardshark 0"


@pytest.mark.parametrize("name, value, refused", [
    (("run", "settings", "seed"), 5, REBUILT),
    (("run", "settings", "num_envs"), 15, REBUILT),
    (("run", "settings", "variant"), KUHN3[1], REBUILT),
    (("run", "settings", "steps_per_env"), 6, None),
    (("run", "settings", "updates_per_look"), 2, None),
    (("run", "spec", "info_state_key_version"), 99, REBUILT),
    (("run", "tables"), "0" * 64, REBUILT),
    (("run", "looks", -1, "updates"), 1, None),
    (("run", "looks", 0, "metrics"), {"gain": 1.0}, None),
    (("run", "segments", 0, "stop"), {"step_limit": {"steps": 5 * STEPS}}, None),
    (("unfinished", "game", 3), 77, REBUILT),
    (("unfinished", "actions", 3), [4, 4, 4, 4], REBUILT),
    (("state",), ["dict", []], r'after load_state_dict, state_dict\(\)\["weights"\] differs'),
])
def test_a_changed_field_is_refused_or_ends_the_run_otherwise(paused, unsaved, name, value, refused):
    folder, whole = paused

    def put(content):
        for part in name[:-1]:
            content = content[part]
        assert content[name[-1]] != value
        content[name[-1]] = value

    change(folder, put)
    unsaved()
    learner = Full()
    if name == ("state",):
        learner.load_state_dict = lambda state: None
    if refused:
        with pytest.raises(ValueError, match=refused) as error:
            Trainer.resume(folder, learner)
        gives_nothing_away(error.value)
        assert hasattr(learner, "context") == (name == ("state",))  # touched last, not before the games are right
    else:
        assert ends(Trainer.resume(folder, learner), learner) != later(whole, 2)


def gives_nothing_away(error):
    seen, told = error, []
    while seen:
        told += [repr(seen), repr(vars(seen)), repr(pickle.dumps(seen))]
        seen = seen.__cause__ or seen.__context__
    assert str(SETTINGS["seed"]) not in "".join(told) and "actions" not in "".join(told) and "4, 4" not in "".join(told)


def test_a_damaged_file_says_so_and_gives_nothing_away(paused, unsaved):
    folder, whole = paused
    good, parts = (folder / FILE).read_bytes(), saved(folder)
    np.savez(folder / FILE, **parts | {"text": parts["text"][:-9]})  # whole for the zip format, broken inside
    cut = [(folder / FILE).read_bytes(), good[:-30], good[: len(good) // 2], b"", b"no zip"]
    flipped = [good[:i] + bytes([good[i] ^ 0x41]) + good[i + 1:]
               for i in (*range(0, len(good) - 22, 499), *range(len(good) - 22, len(good)))]  # the last 22 say where all lies
    refused = 0
    unsaved()
    for data in cut + flipped:
        (folder / FILE).write_bytes(data)
        learner = Full()
        try:
            resumed = Trainer.resume(folder, learner)
        except ValueError as error:
            refused += 1
            assert str(error) == (f'the checkpoint in "{folder.as_posix()}" is damaged, so the run cannot go on from it. '
                                  "Start a new run in another folder") and error.__context__ is None
            gives_nothing_away(error)
        else:  # a byte without a meaning, such as one of the time in the zip format
            assert data in flipped and ends(resumed, learner) == later(whole, 2)
    assert refused >= len(cut) + len(flipped) // 2
    (folder / FILE).unlink()
    (folder / FILE).mkdir()  # cannot be read, and says nothing about the content
    with pytest.raises(OSError):
        Trainer.resume(folder, Full())


def test_a_folder_says_what_it_holds(paused, tmp_path, monkeypatch):
    folder, _ = paused
    name = folder.as_posix()
    with pytest.raises(ValueError) as error:
        train(Full(), folder)
    assert str(error.value) == (f'checkpoint_dir is "{name}", which already holds a run. Go on with Trainer.resume("{name}", '
                                "learner), or name a new folder")
    with pytest.raises(ValueError, match="which is not empty. Name a new or an empty folder$"):
        train(Full(), tmp_path)
    cut_off = tmp_path / "a" / "b"
    first, second = train(Full(), cut_off), train(Full(), cut_off)
    (cut_off / NEW).write_bytes(b"half")
    for nothing in (cut_off, tmp_path / "nowhere", folder / FILE):
        with pytest.raises(ValueError, match='" holds no checkpoint. It must be a folder that a Trainer was given as checkpoint_dir$'):
            Trainer.resume(nothing, Full())
    first.run()
    with pytest.raises(ValueError, match="already holds a run"):  # not when it was made, but now
        second.run()
    with pytest.raises(RuntimeError) as error:
        first.run()
    assert str(error.value) == ("a Trainer runs once. To go on from its last checkpoint, use "
                                f'Trainer.resume("{cut_off.as_posix()}", learner) with a new learner')
    change(folder, lambda content: content.update(format=2, cardshark="9.9", run=None, unfinished=None))
    with pytest.raises(ValueError, match="has format 2, but this version of cardshark reads format 1. Use the version "
                                         "that wrote it: cardshark 9.9$"):
        Trainer.resume(folder, Full())


def test_a_relative_folder_stays_where_it_was(tmp_path, monkeypatch):
    monkeypatch.chdir(tmp_path)
    run = train(Full(), "runs/one")
    monkeypatch.chdir(Path(tmp_path.anchor))
    run.run()
    assert (tmp_path / "runs/one" / FILE).exists() and run._folder.shown == '"runs/one"'


@pytest.mark.parametrize("error", [KeyboardInterrupt(), OSError("disk full")])
@pytest.mark.parametrize("owner, name", [(np, "savez"), (os, "fsync"), (os, "replace")])
@pytest.mark.parametrize("after", [False, True])
def test_whatever_happens_while_writing_a_whole_file_is_left(paused, monkeypatch, error, owner, name, after):
    folder, whole = paused
    real, calls = getattr(owner, name), []

    def fails(*given, **named):  # at the look; the first save is the one at the start of `run`
        calls.append(name)
        if len(calls) == 1 or after:
            real(*given, **named)
        if len(calls) == 2:
            raise error

    run = Trainer.resume(folder, Full())
    with monkeypatch.context() as patch, pytest.raises(type(error)) as raised:
        patch.setattr(owner, name, fails)
        run.run()
    assert raised.value is error and os.listdir(folder) == [FILE]
    learner, replaced = Full(), name == "replace" and after
    resumed = Trainer.resume(folder, learner)
    assert len(resumed.looks) == 3 + replaced and ends(resumed, learner) == later(whole, 2 + replaced)


@pytest.mark.parametrize("times", [3, 99])
def test_a_file_that_somebody_reads_is_replaced_a_little_later(paused, monkeypatch, times):
    folder, whole = paused
    real, waits, left, before = os.replace, [], [times], (folder / FILE).read_bytes()

    def held(*names):
        left[0] -= 1
        if left[0] >= 0:
            raise PermissionError("held")
        real(*names)

    monkeypatch.setattr(os, "replace", held)
    monkeypatch.setattr(checkpoint.time, "sleep", waits.append)
    learner = Full()
    run = Trainer.resume(folder, learner)
    if times == 3:
        assert ends(run, learner) == later(whole, 2) and waits == [0.1] * 3
    else:
        with pytest.raises(PermissionError, match="held"):
            run.run()
        assert waits == [0.1] * 10 and (folder / FILE).read_bytes() == before


class Tied(Full):
    """Two entries of its state are one array, and it takes them back without a thought for that."""

    def on_start(self, context):
        super().on_start(context)
        self.slots[2] = self.weights
        self.slots[0] = np.asfortranarray(self.slots[0])

    def update(self):
        self.slots[2] += 0.01
        return super().update()


def test_an_array_that_stands_twice_comes_back_as_one(tmp_path):
    whole, learner = Tied(), Tied()
    end = ends(train(whole, None), whole)
    train(Tied(), tmp_path / "run", looks=2).run()
    assert ends(Trainer.resume(tmp_path / "run", learner, stop=StepLimit(STEPS * 4)), learner) == later(end, 2)
    assert learner.weights is learner.slots[2] and learner.weights is not learner.slots[0]
    assert not learner.slots[0].flags.c_contiguous  # still stored by columns, or sums could differ in their last bit


class Tensor:
    """Stands for that of PyTorch."""


@pytest.mark.parametrize("state, text", [
    ({"net": {"bias": Tensor()}}, 'state_dict()["net"]["bias"] is a Tensor, but a checkpoint holds only NumPy arrays, numbers, text, '
     "None, and lists, tuples and dicts of them. Turn it into an array, and back in load_state_dict"),
    ({"a": [1, np.array([None])]}, 'state_dict()["a"][1] is an array of object, but a checkpoint holds only '),
    ({0: {(1, 2): 3}}, "state_dict()[0] has the key (1, 2), but in a checkpoint a key must be text or a whole number"),
    ([1], "state_dict() returned a list, but must return a dict"),
])
@pytest.mark.parametrize("updates", [0, 1])
def test_a_state_that_no_file_can_hold_is_refused_early(tmp_path, state, text, updates):
    learner = Full()
    learner.state_dict = lambda: state if len(learner.seen) == updates else {}
    run = train(learner, tmp_path / "run", updates_per_look=3)
    with pytest.raises(ValueError) as error:
        run.run()
    assert str(error.value).startswith(text) and len(learner.seen) == updates
    assert os.listdir(tmp_path / "run") == [FILE] * updates


def test_what_a_file_holds_comes_back_with_its_type():
    big = np.asfortranarray(np.arange(6.0).reshape(2, 3))
    state = {"a": {1: (True, 1, 1.0, None, "é"), "1": [np.float32(0.1), np.int64(2), np.bool_(True), 2**127 + 1]}, "nan": float("nan"),
             "zero": -0.0, "f": big, "c": np.array([1 + 2j]), "none": np.zeros((0, 3), np.int8), "scalar": np.array(5)}
    arrays, others = [], []
    tree = json.loads(json.dumps(pack(state, "s", arrays)))
    back = unpack(tree, arrays)
    assert repr(back) == repr(state) and [type(v) for v in back["a"]["1"]] == [type(v) for v in state["a"]["1"]]
    assert back["f"].flags.f_contiguous and back["scalar"].shape == ()
    assert difference((tree, arrays), (pack(dict(reversed(back.items())), "s", others), others)) is None
    for path, value in ((("a", 1), (1, 1, 1.0, None, "é")), (("a", 1), (True, 1.0, 1.0, None, "é")), (("zero",), 0.0),
                        (("a", 1), [True, 1, 1.0, None, "é"]), (("f",), big.astype(np.float32)), (("f",), big.reshape(3, 2)),
                        (("f",), big + 1e-16 + 1e-15), (("scalar",), 5), (("new",), 5)):
        now, inner, others = unpack(tree, arrays), None, []
        inner = now if len(path) == 1 else now[path[0]]
        inner[path[-1]] = value
        found = difference((tree, arrays), (pack(now, "s", others), others), "s")
        assert found and found.startswith("s" + "".join(f"[{json.dumps(key)}]" for key in path)), (path, value, found)


def test_a_learner_must_take_back_all_and_keep_it_while_it_gives_its_policy(paused):
    folder, _ = paused

    def policy_writes(learner):
        learner.weights += 1
        return LinearPolicy(learner.weights)

    for name, change_ in (("rng", lambda learner: learner.rng.random() and LinearPolicy(learner.weights)), ("weights", policy_writes)):
        learner = Full()
        learner.policy = lambda learner=learner, change_=change_: change_(learner)
        with pytest.raises(ValueError, match=rf'^after load_state_dict, state_dict\(\)\["{name}"\].* differs from the checkpoint. '
                                             "The learner must take back everything it saved$"):
            Trainer.resume(folder, learner)


def test_another_rule_goes_on_from_the_same_looks(paused):
    folder, whole = paused
    learner = Full()
    resumed = Trainer.resume(folder, learner, stop=StepLimit(STEPS))
    result = resumed.run()  # look 2 has more steps than that already
    assert len(result.looks) == 3 and result.stopped_by == (StepLimit(STEPS),) and not learner.seen
    learner = Full()
    result = Trainer.resume(folder, learner, stop=StepLimit(STEPS * 5 - 7)).run()
    assert [look.number for look in result.looks] == [*range(6)] and learner.context.max_steps == STEPS * 5
    assert learner.seen[:2] == whole[0][2:]
    enough = ExploitabilityAtMost(5.0)  # no look has a figure, so the next one must
    result = Trainer.resume(folder, Full(), stop=enough).run()
    assert [list(look.figures) for look in result.looks] == [[]] * 6 + [["exploitability"]] and result.stopped_by == (enough,)
    run = unpack(json.loads(saved(folder)["text"].tobytes())["run"], [])
    assert [part["first_look"] for part in run["segments"]] == [0, 3, 3, 6]
    assert run["segments"][1]["stopped_by"] == [StepLimit(STEPS).to_dict()]


def test_another_rule_is_kept_also_if_the_run_stops_before_the_next_look(once, tmp_path):
    train(Full(), tmp_path / "run", looks=2).run()
    stopped, learner = Full(), Full()
    stopped.update = lambda: (_ for _ in ()).throw(KeyboardInterrupt)
    with pytest.raises(KeyboardInterrupt):
        Trainer.resume(tmp_path / "run", stopped, stop=StepLimit(STEPS * 4)).run()
    assert ends(Trainer.resume(tmp_path / "run", learner), learner) == later(once[1], 2)


def test_an_unknown_old_rule_does_no_harm_if_another_one_is_given(paused):
    folder, whole = paused
    change(folder, lambda content: content["run"]["segments"][0].update(stop={"plateau": {}}))
    learner = Full()
    with pytest.raises(ValueError, match='^this version of cardshark knows no stopping rule "plateau"$'):
        Trainer.resume(folder, learner)
    assert ends(Trainer.resume(folder, learner, stop=StepLimit(STEPS * 4)), learner) == later(whole, 2)


def test_a_run_that_goes_on_with_something_else_says_so(paused):
    folder, whole = paused

    def put(content):
        first = content["run"]["segments"][0]
        content["run"]["segments"] = [first | {"numpy": "1.0", "learner": "Reinforce"}, first | {"numpy": "1.1"}, first]

    change(folder, put)
    learner = Full()
    with pytest.warns(UserWarning) as told:
        resumed = Trainer.resume(folder, learner)
    assert [str(one.message) for one in told] == [
        f"parts of this run used NumPy 1.0 and 1.1 and it goes on with {np.__version__}, so it may not end bit for bit like an "
        "uninterrupted one", "parts of this run used the learner Reinforce and it goes on with Full. If that is another method, "
        "start a new run"]
    assert told[0].filename == __file__ and ends(resumed, learner) == later(whole, 2)


def test_the_processor_has_a_name(monkeypatch):
    name = trainer.processor()
    assert name and (not Path("/proc/cpuinfo").exists() or name not in ("x86_64", ""))
