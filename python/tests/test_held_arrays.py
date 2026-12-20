"""An array that somebody holds never changes, and memory that nobody holds is used again."""

import ctypes
import gc
import os
import pickle
import queue
import sys
import threading
import warnings

import numpy as np
import pytest

from cardshark._native import Tables
from cardshark.errors import BuffersExhausted, IllegalActionError

COLUMNS = list(Tables("leduc", 1, [7], "training", 0, 0).observe())
HOLDERS = {
    "array": lambda array: array,
    "slice": lambda array: array[2:],
    "reshaped": lambda array: array.reshape(-1),
    "memoryview": memoryview,
    "unused capsule": lambda array: array.__dlpack__(),
    "DLPack": np.from_dlpack,
    "pickled without a copy": lambda array: without_copy(array),
}


def without_copy(array):
    buffers = []
    pickle.dumps(array, protocol=5, buffer_callback=buffers.append)
    return buffers[0].raw()


def leduc(tables=8):
    return Tables("leduc", tables, [7], "training", 0, 0)


def move(tables):
    return tables.step(tables.random_actions())


def address(array):
    return array.__array_interface__["data"][0]


def same(one, two):
    return all(one[name].tobytes() == two[name].tobytes() for name in COLUMNS)


def test_a_learner_that_lets_go_needs_memory_for_two_steps():
    tables, seen = leduc(), {name: set() for name in COLUMNS}
    step = tables.observe()
    for _ in range(1000):
        step = move(tables)  # the old step is held until the new one is there
        for name in COLUMNS:
            seen[name].add(address(step[name]))
    assert {len(places) for places in seen.values()} == {2}


def test_whatever_holds_an_array_keeps_it_as_it_is():
    tables, twin, kept = leduc(), leduc(), []
    for holder, hold in HOLDERS.items():
        for name in COLUMNS:
            step = move(tables)
            array = step[name]
            kept.append((f"{holder} of {name}", hold(array), address(array), array.tobytes()))
            del step, array
            move(twin)
    for _ in range(1000):
        step = move(tables)
        assert same(step, move(twin))
        assert {address(step[name]) for name in COLUMNS}.isdisjoint(place for _, _, place, _ in kept)
    places = {place for _, _, place, _ in kept}
    for what, held, place, before in kept:
        if not what.startswith("unused capsule"):
            start = 2 * (len(before) // 8) if what.startswith("slice") else 0
            assert np.asarray(held).tobytes() == before[start:], what
    del held, kept, step
    used, steps = set(), [move(tables) for _ in range(len(HOLDERS) + 2)]
    for step in steps:
        used |= {address(step[name]) for name in COLUMNS}
    assert places <= used


def test_what_a_user_wrote_never_comes_back():
    tables, untouched = leduc(), leduc()
    for number in range(500):
        call = {0: Tables.deal_again, 50: Tables.observe}.get(number % 100, move)
        step = call(tables)
        assert same(step, call(untouched))
        for name in COLUMNS:
            np.frombuffer(step[name], "uint8")[:] = 255
        del step


def test_each_column_is_held_alone():
    tables, rewards, places = leduc(), [], set()
    for _ in range(100):
        step = move(tables)
        rewards.append(step["rewards"])
        places.add(address(step["observation"]))
    assert len({address(array) for array in rewards}) == 100
    assert len(places) == 2


def test_another_thread_may_hold_and_let_go_at_any_time():
    tables, inbox, changed, places = leduc(64), queue.Queue(8), [], set()

    def work():
        while (item := inbox.get()) is not None:
            array, before = item
            del item
            if array.tobytes() != before:
                changed.append(before)
            del array

    thread = threading.Thread(target=work)
    thread.start()
    for number in range(5000):
        array = move(tables)[COLUMNS[number % len(COLUMNS)]]
        places.add(address(array))
        inbox.put((array, array.tobytes()))
        del array
    inbox.put(None)
    thread.join()
    assert not changed
    assert len(places) <= 11 * len(COLUMNS)  # 8 waiting, one at each end, one to write


def test_a_thread_that_python_did_not_start_may_let_go():
    """NumPy's own function for letting go is the start of the thread."""
    tables = leduc()
    array = move(tables)["observation"]
    place, capsule = address(array), array.__dlpack__()
    del array
    python = ctypes.pythonapi
    python.PyCapsule_GetPointer.restype = ctypes.c_void_p
    tensor = python.PyCapsule_GetPointer(ctypes.py_object(capsule), b"dltensor")
    # From here on the capsule leaves the tensor alone.
    python.PyCapsule_SetName(ctypes.py_object(capsule), b"used_dltensor")
    let_go = ctypes.c_void_p.from_address(tensor + 56)  # the last field of DLManagedTensor
    if sys.platform == "win32":
        system = ctypes.WinDLL("kernel32")
        system.CreateThread.restype = ctypes.c_void_p
        thread = system.CreateThread(None, ctypes.c_size_t(0), let_go, ctypes.c_void_p(tensor), 0, None)
        assert system.WaitForSingleObject(ctypes.c_void_p(thread), 30_000) == 0
        system.CloseHandle(ctypes.c_void_p(thread))
    else:
        system, thread = ctypes.CDLL(None), ctypes.c_ulong()
        assert system.pthread_create(ctypes.byref(thread), None, let_go, ctypes.c_void_p(tensor)) == 0
        assert system.pthread_join(thread, None) == 0
    assert address(move(tables)["observation"]) == place


@pytest.mark.skipif(not hasattr(os, "fork"), reason="only Unix has fork")
def test_the_child_of_a_fork_never_hangs():
    tables, stop = leduc(64), threading.Event()
    held = [move(tables) for _ in range(5)]

    def play():
        while not stop.is_set():
            move(tables)

    thread = threading.Thread(target=play)
    thread.start()
    try:
        for _ in range(50):
            with warnings.catch_warnings():
                warnings.simplefilter("ignore")  # Python warns of threads and fork
                child = os.fork()
            if child == 0:
                try:
                    del held
                    move(tables)
                except RuntimeError:
                    pass  # the other thread was in the middle of a step
                finally:
                    os._exit(0)
            assert os.waitpid(child, 0)[1] == 0
    finally:
        stop.set()
        thread.join()


def test_an_array_that_goes_in_the_middle_of_a_call_is_no_trouble():
    """Garbage collection can free one while ours are made, and its hooks can call us."""
    tables, results = leduc(), []

    def again(phase, info):
        try:
            tables.observe()
        except RuntimeError as error:
            results.append(str(error))

    threshold = gc.get_threshold()
    gc.callbacks.append(again)
    gc.set_threshold(1)
    try:
        for _ in range(300):
            ring = [move(tables)]
            ring.append(ring)
            del ring
    finally:
        gc.callbacks.remove(again)
        gc.set_threshold(*threshold)
    assert set(results) <= {"another thread is using this environment. Give each thread its own"}


def test_a_step_that_never_becomes_arrays_breaks_the_environment(monkeypatch):
    def fails(*_):
        raise MemoryError("no memory for an array")

    with monkeypatch.context() as patched:
        patched.setattr(np, "frombuffer", fails)
        tables = leduc()
    with pytest.raises(MemoryError, match="no memory for an array"):
        tables.observe()
    with pytest.raises(RuntimeError, match="an earlier call stopped halfway"):
        tables.observe()


def test_a_cycle_holds_until_it_is_collected():
    tables = leduc()
    gc.disable()
    try:
        ring = [move(tables)["observation"]]
        place = address(ring[0])
        ring.append(ring)
        del ring
        assert place not in {address(move(tables)["observation"]) for _ in range(10)}
        gc.collect()
        assert place in {address(move(tables)["observation"]) for _ in range(2)}
    finally:
        gc.enable()


def test_a_refused_step_keeps_no_memory():
    tables, places = leduc(), set()
    for _ in range(100):
        with pytest.raises(IllegalActionError):
            tables.step([9] * 8)
        places.add(address(tables.observe()["observation"]))
    assert len(places) == 1


def test_arrays_outlive_their_tables():
    tables = leduc()
    step = move(tables)
    before = {name: step[name].tobytes() for name in COLUMNS}
    del tables
    gc.collect()
    others = [move(leduc()) for _ in range(20)]
    assert others and {name: step[name].tobytes() for name in COLUMNS} == before


def test_too_many_held_steps_warn_once_and_then_stop_before_anything_moves():
    """A step of 40,000 tables has 32.28 MB, so 3 stay below half of 256 MB and 7 below all of it."""
    tables, twin = leduc(40_000), leduc(40_000)
    held = [move(tables) for _ in range(4)]
    with pytest.warns(UserWarning) as warned:
        held += [move(tables) for _ in range(3)]
    assert [str(one.message) for one in warned] == [
        "you still hold arrays of 4 earlier steps. They stay valid but use 129 MB, and with 7 whole steps "
        "the memory is full. To save memory, keep only the fields you need, not the whole step"
    ]
    actions = tables.random_actions()
    for call in (tables.observe, tables.deal_again, lambda: tables.step(actions)):
        with pytest.raises(BuffersExhausted) as error:
            call()
        assert str(error.value) == (
            "you still hold arrays of 7 earlier steps. They use 226 MB, mostly for final_observation, and the "
            "limit is 256 MB. Keep fewer steps, or only the fields you need, not the whole step"
        )
    for step in held:
        assert same(step, move(twin))
    del step
    held.clear()
    # All of the memory is free now, but not in the sizes that are needed next.
    observations = []
    for _ in range(21):
        step, expected = move(tables), move(twin)
        assert same(step, expected)
        observations.append(step["observation"])


def test_cycles_are_collected_before_anybody_is_warned_or_refused():
    tables = leduc(40_000)
    gc.disable()
    try:
        for _ in range(20):
            ring = [move(tables)]
            ring.append(ring)
            del ring
    finally:
        gc.enable()


def test_a_warning_that_is_an_error_moves_nothing():
    tables, twin = leduc(40_000), leduc(40_000)
    held = [move(tables) for _ in range(4)]
    with pytest.raises(UserWarning):  # the settings of these tests make it one
        move(tables)
    for step in [*held, move(tables)]:
        assert same(step, move(twin))
