"""Setting up environments. Everything but the options of a game is checked here."""

import secrets
from collections.abc import Iterable, Mapping
from typing import Never

from cardshark._native import Tables, describe, games
from cardshark.env.env import Env, VecEnv
from cardshark.env.spec import read
from cardshark.env.whole import checked, whole

ORIGINS = ("training", "evaluation")


def make(game_id, variant=None, seed=None, *, origin="training", first_env=0, first_game=0,
         max_held_mb=None, **unknown: Never) -> Env:
    """Set up one table for a game such as "leduc".

    Nothing is dealt before `reset()`.

    game_id      In lower case, such as "kuhn". Any other name is refused with a list of all games.
    variant      The options of the game that differ from their default, such as
                 {"players": 3, "ranks": 4}.
    seed         A whole number below 2^64. The same seed deals the same games. Without one, the
                 operating system chooses, and `seed` of the environment says what it chose.
    origin       "training" or "evaluation": what the games are for. The same seed deals different
                 cards for each, so that no model is judged by games it was trained on.
    first_env    The number of this table, to split one seed among several programs.
    first_game   The number of the first game, to go on after an earlier run.
    max_held_mb  None, or how many MB the arrays of earlier steps that you still hold may use. Beyond
                 it, a step raises `BuffersExhausted`; copy the rows you keep. On Linux, a learner
                 that keeps every step can be stopped by the system without an error; set
                 `max_held_mb` to get one.
    """
    return Env(*_set_up("make", unknown, game_id, 1, variant, seed, origin, first_env, first_game,
                        max_held_mb))


def make_vec(game_id, num_envs, variant=None, seed=None, *, origin="training", first_env=0,
             first_game=0, max_held_mb=None, **unknown: Never) -> VecEnv:
    """Set up `num_envs` tables that play the same game side by side.

    Unlike Gymnasium, a step is one object and not a tuple, and a finished table shows its next game
    at once. With twice the tables and equally long rollouts, a learner updates half as often for the
    same number of games. For an evaluation, pass origin="evaluation". The arguments are those of
    `make`, but for two:

    seed         One number: table i plays the games of `make(..., seed=seed, first_env=first_env + i)`.
                 Or a sequence of different ones: table i plays those of `make(..., seed=seed[i])`.
    first_env    The number of the first table.
    """
    num_envs = checked("num_envs", num_envs, 1, 2**32 - 1)
    return VecEnv(num_envs, *_set_up("make_vec", unknown, game_id, num_envs, variant, seed, origin,
                                     first_env, first_game, max_held_mb))


def _set_up(call, unknown, game_id, tables, variant, seed, origin, first_env, first_game, max_held_mb):
    if not isinstance(variant, Mapping | None):
        raise ValueError(f"variant is {variant!r}, but must be a mapping such as "
                         '{"players": 3, "ranks": 4}')
    game_id, options = str(game_id), dict(variant or {})
    if unknown:
        raise ValueError(_unknown(call, unknown, game_id, options))
    spec = read(describe(game_id, options))
    if origin not in ORIGINS:
        raise ValueError(f'origin is {origin!r}, but must be "training" or "evaluation"')
    why = f", so that {tables} tables fit" if tables > 1 else ""
    first_env = checked("first_env", first_env, 0, 2**32 - tables, why)
    first_game = checked("first_game", first_game, 0, 2**48 - 1)
    if max_held_mb is not None:
        max_held_mb = checked("max_held_mb", max_held_mb, 1, 2**63 - 1)

    def start(seed, unfinished=None):
        seed = secrets.randbits(64) if seed is None else _seed(seed, tables, first_env)
        seeds = [seed] if isinstance(seed, int) else seed
        return seed, Tables(game_id, options, tables, seeds, origin, first_env, first_game,
                            max_held_mb, unfinished)

    return spec, start, seed, origin, first_env, first_game


def _unknown(call, unknown, game_id, options):
    """Why keywords are refused. For options of the game it names the whole cure, as the game does."""
    if game_id not in games():
        describe(game_id, {})  # refuses, and says which games there are
    for name in unknown:
        if name not in games()[game_id]:
            takes = "game_id, num_envs, variant" if call == "make_vec" else "game_id, variant"
            return (f'{call} has no argument "{name}"; it takes {takes}, seed, origin, first_env, '
                    "first_game, max_held_mb")
    cure = options | unknown
    shown = ", ".join(f'"{name}": {value!r}' for name, value in cure.items())
    text = (f'{call} has no argument "{next(iter(unknown))}". Options of the game go into variant: '
            f"variant={{{shown}}}")
    try:
        describe(game_id, cure)
    except ValueError as error:
        text += f"\n{error}"
    return text


def _seed(seed, tables, first_env):
    """One number, or a tuple of one for each table."""
    if whole(seed) is not None or not isinstance(seed, Iterable):
        return checked("seed", seed, 0, 2**64 - 1)
    seeds = [checked(f"seed[{i}]", value, 0, 2**64 - 1) for i, value in enumerate(seed)]
    if len(seeds) == 1:
        return seeds[0]
    if len(seeds) != tables:
        raise ValueError(f"seed has {len(seeds)} numbers, but must be one number, or one for each "
                         f"table ({tables})")
    if first_env:
        raise ValueError(f"first_env is {first_env}, but must be 0 if each table has its own seed")
    first = {}
    for i, value in enumerate(seeds):
        if first.setdefault(value, i) != i:
            raise ValueError(f"seed[{i}] is {value}, but must differ from seed[{first[value]}], or both "
                             "tables play the same games")
    return tuple(seeds)
