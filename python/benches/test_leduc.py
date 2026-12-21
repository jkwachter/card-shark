"""How long one step of 256 Leduc tables takes through Python: ten runs of each kind in one program.

random    each action chosen at random among the legal ones, in NumPy from `action_mask` (SRS M-3)
recorded  the same actions, chosen beforehand, as `recorded` of cardshark-bench
binding   as recorded, through `_native.Tables` alone, without `VecEnv` and `VecStep` (reported only)
kept_128  as recorded, but the last 128 steps stay held, as by a learner collecting them (reported only)
engine    the engine chooses at random, as `random` of cardshark-bench does natively (reported only)

Every run plays the same games from seed 1 and drops the step before; only the last 128 are kept
in kept_128. A fast step that is wrong counts for nothing, so the steps are compared with a
fingerprint of every column of every step before and after the runs, and each run's held steps
with the last of that comparison.
"""

import hashlib
from collections import deque
from dataclasses import fields

import numpy as np
import pytest

from cardshark import VecStep, make_vec

TABLES, ROUNDS, WARMUP, RUNS, SEED = 256, 2000, 50, 10, 1
KINDS = ("random", "recorded", "binding", "kept_128", "engine")
COLUMNS = tuple(field.name for field in fields(VecStep))
# Of the first step and the WARMUP + ROUNDS steps after it, for each way of choosing. Any value, type or
# shape of any column changes it.
FINGERPRINTS = {"numpy": "a0447ca712b4fdbf16d9b8cc1b1396e2df3d1fc096465c6b76cbac158ae4bc17", "engine": "6c84642e6a3cacb8abcf9d884c8e90762b3c88e4e6a3798aa9cb97d3b4d25d13"}


def digest(columns: dict) -> bytes:
    """Of one step: every column with its name, type, shape and bytes."""
    total = hashlib.sha256()
    for name in COLUMNS:
        array = np.asarray(columns[name])
        total.update(f"{name} {array.dtype.str} {array.shape} ".encode())
        total.update(array.tobytes())
    return total.digest()


def columns(step: VecStep) -> dict:
    return {name: getattr(step, name) for name in COLUMNS}


def tables():
    env = make_vec("leduc", TABLES, seed=1)
    return env, env.reset()


def choose(numbers: np.random.Generator, mask: np.ndarray) -> np.ndarray:
    """For each row, one of the legal actions, each equally likely."""
    return np.argmax(np.where(mask, numbers.random(mask.shape), -1.0), axis=1)


def record(choice: str, steps=WARMUP + ROUNDS):
    """Seed 1 with random actions chosen in NumPy or by the engine: the actions, the digest of each step, and
    the fingerprint of all."""
    (env, step), numbers = tables(), np.random.default_rng(SEED)
    actions, digests = [], [digest(columns(step))]
    for _ in range(steps):
        engine = np.asarray(env._tables.random_actions(), np.int64) if choice == "engine" else None
        actions.append(choose(numbers, step.action_mask) if engine is None else engine)
        step = env.step(actions[-1])
        digests.append(digest(columns(step)))
    return actions, digests, hashlib.sha256(b"".join(digests)).hexdigest()


@pytest.fixture(scope="module")
def recording():
    found = {choice: record(choice) for choice in FINGERPRINTS}
    if wrong := {choice: one[2] for choice, one in found.items() if one[2] != FINGERPRINTS[choice]}:
        pytest.fail(f"Python shows other steps than before (fingerprints {wrong}), so no figure counts. "
                    "Pin a new fingerprint only if the change of a column was intended.")
    return found


@pytest.mark.parametrize(("run", "kind"), [(run, kind) for run in range(RUNS) for kind in KINDS])
def test_leduc_256(benchmark, figures, recording, run, kind):
    recorded, digests, _ = recording["engine" if kind == "engine" else "numpy"]
    (env, first), actions, numbers = tables(), iter(recorded), np.random.default_rng(SEED)
    held = deque([first], maxlen=128 if kind == "kept_128" else 1)
    act = {"random": lambda: choose(numbers, held[-1].action_mask),
           "engine": env._tables.random_actions}.get(kind, lambda: next(actions))
    move = env._tables.step if kind == "binding" else env.step

    def one():
        chosen = act()
        if len(held) == held.maxlen:
            held.popleft()
        held.append(move(chosen))

    benchmark.group = kind
    benchmark.pedantic(one, rounds=ROUNDS, warmup_rounds=WARMUP, iterations=1)
    kept = [digest(old if isinstance(old, dict) else columns(old)) for old in held]
    assert kept == digests[-len(kept):], "this run played other steps than the comparison, or changed kept ones"
    figures.setdefault(kind, []).append((benchmark.stats.stats.mean, benchmark.stats.stats.median, TABLES))


def test_after_the_runs_python_still_shows_the_steps_of_the_fingerprints(recording):
    """A fault that the runs left behind and that is gone by their last step shows here. Untimed."""
    assert {choice: record(choice)[2] for choice in FINGERPRINTS} == FINGERPRINTS
