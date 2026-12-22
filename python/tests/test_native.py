"""The engine as Python sees it. Users never call `Tables` themselves."""

import json
import pickle
import sys
import threading
import zlib

import numpy as np
import pytest

from cardshark._native import Tables
from cardshark.errors import IllegalActionError

TYPES = {
    "observation": ("float32", (62,)),
    "action_mask": ("bool", (5,)),
    "current_player": ("int64", ()),
    "rewards": ("float32", (2,)),
    "reward_units": ("int64", (2,)),
    "terminated": ("bool", ()),
    "truncated": ("bool", ()),
    "final_observation": ("float32", (2, 62)),
    "final_game_number": ("int64", ()),
    "env_id": ("int64", ()),
    "game_number": ("int64", ()),
}


def leduc(tables=8, seeds=(7,), first_env=0, first_game=0):
    return Tables("leduc", {}, tables, list(seeds), "training", first_env, first_game)


def same(one, two, rows=slice(None), other_rows=slice(None)):
    return all(np.array_equal(one[name][rows], two[name][other_rows]) for name in TYPES if name != "env_id")


# The same numbers as in crates/cardshark-batch/tests/engine/binding.rs.
@pytest.mark.parametrize("game, origin, expected", [
    ("kuhn", "training", 0xA2E2B7B4),
    ("leduc", "training", 0xBDF6E0B9),
    ("leduc", "evaluation", 0xEA8C9C21),
])
def test_every_byte_is_the_engines(game, origin, expected):
    tables, checksum = Tables(game, {}, 8, [7], origin, 3, 5), 0
    for number in range(200):
        if number == 0:
            step = tables.observe()
        elif number == 100:
            step = tables.deal_again()
        else:
            step = tables.step(tables.random_actions())
        for column in step.values():
            checksum = zlib.crc32(column.tobytes(), checksum)
    assert checksum == expected


def test_columns_have_their_types_and_belong_to_the_caller():
    tables = leduc()
    step = tables.observe()
    assert {name: (str(a.dtype), a.shape[1:]) for name, a in step.items()} == TYPES
    assert all(len(a) == 8 and a.flags.writeable and a.flags.c_contiguous for a in step.values())
    held = {name: a.copy() for name, a in step.items()}
    for _ in range(50):
        later = tables.step(tables.random_actions())
        assert not any(np.shares_memory(step[name], later[name]) for name in TYPES)
    assert same(step, held)


def test_a_table_plays_the_same_games_alone():
    many, one_of_many = leduc(), leduc(1, first_env=3)
    seeds, one_seed = leduc(3, seeds=(5, 6, 7)), leduc(1)
    for _ in range(100):
        actions = many.random_actions(), seeds.random_actions()
        assert same(many.step(actions[0]), one_of_many.step(actions[0][3:4]), slice(3, 4))
        assert same(seeds.step(actions[1]), one_seed.step(actions[1][2:]), slice(2, 3))


def test_key_and_legal_actions_are_those_of_the_deciding_seat():
    tables, one_of_many = leduc(), leduc(1, first_env=3)
    words = ["fold", "check", "call", "bet", "raise"]
    seen, step = set(), tables.observe()
    one_of_many.observe()
    for _ in range(50):
        keys, legal = tables.info_state_key(), tables.legal_actions()
        assert [type(key) for key in keys] == [bytes] * 8
        # The first byte is the version of the format, the second the seat plus 1.
        assert [list(key[:2]) for key in keys] == [[1, player + 1] for player in step["current_player"]]
        for row, mask in zip(legal, step["action_mask"]):
            assert list(row.items()) == [(words[i], i) for i in np.flatnonzero(mask)]
            seen.update(row)
        assert (one_of_many.info_state_key(), one_of_many.legal_actions()) == (keys[3:4], legal[3:4])
        actions = tables.random_actions()
        step = tables.step(actions)
        one_of_many.step(actions[3:4])
    assert seen == set(words)
    # One key in full. The zeros at its end belong to it.
    whole = "0101000000000000020000000001000000000100050000000002000001000000"
    assert leduc(1).info_state_key() == [bytes.fromhex(whole)]


def test_nothing_but_the_step_holds_its_memory():
    def references(array):
        """To the array and to all below it, down to the memory."""
        counts = []
        while array is not None:
            counts.append(sys.getrefcount(array))
            array = getattr(array, "base", None)
        return counts

    # An array of NumPy's own over the memory of something else.
    step = leduc().observe() | {"usual": np.frombuffer(bytes(8), "int64").reshape((1,))}
    counts = {name: references(step[name]) for name in step}
    assert len(counts["usual"]) == 3
    assert counts == dict.fromkeys(step, counts["usual"])


@pytest.mark.parametrize("seat", [0, 1])
@pytest.mark.parametrize("action, name", [(2, "call"), (9, None), (-1, None)])
def test_an_illegal_action_moves_nothing_and_says_what_is_legal(action, name, seat):
    tables, twin = leduc(), leduc()
    for _ in range(seat):  # seat 0 checks, so seat 1 has the same choice
        assert same(tables.step([1] * 8), twin.step([1] * 8))
    actions = tables.random_actions()
    with pytest.raises(IllegalActionError) as caught:
        tables.step([*actions[:3], action, *actions[4:]])
    for error in (caught.value, pickle.loads(pickle.dumps(caught.value))):
        parts = (error.index, error.env_id, error.seat, error.action, error.name, error.legal_actions)
        assert parts == (3, 3, seat, action, name, {"check": 1, "bet": 3})
        assert str(error) == (
            f"actions[3] is {action} ({name or 'no such action'}), but seat {seat} may only choose "
            "1 (check) or 3 (bet) now. No table has moved"
        )
    assert same(tables.step(actions), twin.step(actions))


def test_actions_may_have_any_whole_type():
    tables, twin = leduc(), leduc()
    for dtype in ("int8", "uint8", "int32", "int64", "uint64", ">i4"):
        actions = np.array(tables.random_actions(), dtype)
        assert same(tables.step(actions), twin.step(actions.tolist()))


@pytest.mark.parametrize("actions, text", [
    ([1] * 7, r"actions have shape \(7,\), but must have shape \(8,\): one for each row of the last step"),
    ([[1]] * 8, r"actions have shape \(8, 1\), but must have"),
    ([1.0] * 8, "actions are float64, but must be whole numbers"),
    ([True] * 8, "actions are bool, but must be whole numbers"),
])
def test_other_actions_are_refused(actions, text):
    with pytest.raises(ValueError, match=text):
        leduc().step(actions)


def test_another_thread_runs_during_a_step_and_may_not_use_the_tables():
    tables, refusals, done = leduc(20_000), [], threading.Event()

    def look():
        while not refusals and not done.is_set():
            try:
                tables.observe()
            except RuntimeError as error:
                refusals.append(str(error))

    def step():
        while not refusals and not done.is_set():
            try:
                tables.deal_again()
            except RuntimeError as error:
                refusals.append(str(error))

    threads = [threading.Thread(target=look), threading.Thread(target=step)]
    for thread in threads:
        thread.start()
    threads[0].join(timeout=20)
    done.set()
    threads[1].join()
    assert set(refusals) == {"another thread is using this environment. Give each thread its own"}


def test_after_a_stop_halfway_every_call_says_so():
    tables = leduc(first_game=2**48 - 1)
    with pytest.raises(RuntimeError, match="game number 281474976710656 is too large"):
        for _ in range(50):
            tables.step(tables.random_actions())
    readers = (tables.observe, tables.random_actions, tables.info_state_key, tables.legal_actions)
    for call in (*readers, tables.deal_again, lambda: tables.step([1] * 8)):
        with pytest.raises(RuntimeError, match="an earlier call stopped halfway.* Make a new environment"):
            call()


@pytest.mark.parametrize("game", ["kuhn", "leduc"])
def test_tables_rebuilt_from_a_file_go_on_alike(game):
    tables = Tables(game, {}, 64, [7], "evaluation", 3, 5)
    for _ in range(61):
        tables.step(tables.random_actions())
    saved = tables.unfinished()
    assert list(saved) == ["format", "game", "actions"] and saved["format"] == 1
    assert [] in saved["actions"] and max(map(len, saved["actions"])) > 1
    twin = Tables(game, {}, 64, [7], "evaluation", 3, 0, unfinished=json.loads(json.dumps(saved)))
    assert twin.unfinished() == saved == tables.unfinished()
    step, other = tables.observe(), twin.observe()
    for _ in range(40):
        assert same(step, other) and tables.info_state_key() == twin.info_state_key()
        actions = tables.random_actions()
        assert actions == twin.random_actions()
        step, other = tables.step(actions), twin.step(actions)


GOOD = {"format": 1, "game": [4, 0], "actions": [[1, 3], []]}


@pytest.mark.parametrize("saved, text", [
    (GOOD | {"format": 2, "game": None}, "cannot be read: ValueError: it has format 2, not 1"),
    ({"format": 1, "game": [4, 0]}, "cannot be read: KeyError: 'actions'"),
    (GOOD | {"shuffle": [0, 0]}, "three fields, two of them with 2 entries"),
    (GOOD | {"game": [4]}, "three fields, two of them with 2 entries"),
    (GOOD | {"actions": [[1, 3]]}, "three fields, two of them with 2 entries"),
    (GOOD | {"game": [-4, 0]}, "cannot be read: OverflowError"),
    (GOOD | {"actions": [["1"], []]}, "cannot be read: TypeError"),
    ([4, 0], "cannot be read: TypeError"),
    (GOOD | {"game": [4, 2**48]}, "game number 281474976710656 is too large"),
    (GOOD | {"actions": [[1], [2]]}, "^table 1: action 0 of game 0 is not legal there, or ends the game$"),
])
def test_unfinished_games_that_do_not_fit_are_refused(saved, text):
    assert Tables("leduc", {}, 2, [7], "training", 0, 0, unfinished=GOOD).unfinished() == GOOD
    with pytest.raises(ValueError, match=text) as error:
        Tables("leduc", {}, 2, [7], "training", 0, 0, unfinished=saved)
    assert "[1, 3]" not in str(error.value)  # with the seed, the actions give away every hand


def test_what_cannot_be_set_up_is_refused():
    with pytest.raises(ValueError, match='there is no game "Leduc"; there are: kuhn, leduc'):
        Tables("Leduc", {}, 1, [7], "training", 0, 0)
    with pytest.raises(MemoryError, match=r"4294967295 tables of leduc need at least \d{4,} GB, which the system"):
        leduc(2**32 - 1)
