"""How long one step of 256 Leduc tables takes through Python: ten runs of each kind in one program.

random    the engine chooses each action at random, as `random` of cardshark-bench does natively
recorded  the same actions, chosen beforehand, as `recorded` of cardshark-bench
binding   as recorded, through `_native.Tables` alone, without `VecEnv` and `VecStep` (reported only)
kept_128  as recorded, but the last 128 steps stay held, as by a learner collecting them (reported only)

Every run plays the same games from seed 1 and drops the step before; only the last 128 are kept
in kept_128. A fast step that is wrong counts for nothing, so the steps are first compared with a
fingerprint of every column of every step, and each run's held steps with the last of the comparison.
"""

import hashlib
from collections import deque
from dataclasses import fields

import numpy as np
import pytest

from cardshark import VecStep, make_vec

TABLES, ROUNDS, WARMUP, RUNS = 256, 2000, 50, 10
KINDS = ("random", "recorded", "binding", "kept_128")
COLUMNS = tuple(field.name for field in fields(VecStep))
# Of the first step and the WARMUP + ROUNDS steps after it. Any value, type or shape of any column changes it.
FINGERPRINT = "6c84642e6a3cacb8abcf9d884c8e90762b3c88e4e6a3798aa9cb97d3b4d25d13"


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


def record(steps=WARMUP + ROUNDS):
    """The engine's random actions from seed 1, the digest of each step, and the fingerprint of all."""
    env, first = tables()
    actions, digests = [], [digest(columns(first))]
    for _ in range(steps):
        actions.append(np.asarray(env._tables.random_actions(), dtype=np.int64))
        digests.append(digest(columns(env.step(actions[-1]))))
    return actions, digests, hashlib.sha256(b"".join(digests)).hexdigest()


@pytest.fixture(scope="module")
def recording():
    actions, digests, fingerprint = record()
    if fingerprint != FINGERPRINT:
        pytest.fail(f"Python shows other steps than before (fingerprint {fingerprint}), so no figure counts. "
                    "Pin the new fingerprint only if the change of a column was intended.")
    return actions, digests


@pytest.mark.parametrize(("run", "kind"), [(run, kind) for run in range(RUNS) for kind in KINDS])
def test_leduc_256(benchmark, figures, recording, run, kind):
    recorded, digests = recording
    (env, _), actions = tables(), iter(recorded)
    step = {"random": lambda: env.step(env._tables.random_actions()),
            "binding": lambda: env._tables.step(next(actions))}.get(kind, lambda: env.step(next(actions)))
    held = deque(maxlen=128 if kind == "kept_128" else 1)

    def one():
        if len(held) == held.maxlen:
            held.popleft()
        held.append(step())

    benchmark.group = kind
    benchmark.pedantic(one, rounds=ROUNDS, warmup_rounds=WARMUP, iterations=1)
    kept = [digest(old if kind == "binding" else columns(old)) for old in held]
    assert kept == digests[-len(kept):], "this run played other steps than the comparison, or changed kept ones"
    figures.setdefault(kind, []).append((benchmark.stats.stats.mean, benchmark.stats.stats.median, TABLES))
