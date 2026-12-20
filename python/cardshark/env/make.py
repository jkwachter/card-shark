"""Setting up environments. Everything but the options of a game is checked here."""

import secrets
from collections.abc import Mapping

from cardshark._native import Tables
from cardshark.env.env import Env
from cardshark.env.whole import checked

ORIGINS = ("training", "evaluation")


def make(game_id, variant=None, seed=None, *, origin="training", first_env=0, first_game=0) -> Env:
    """Set up one table for a game such as "leduc".

    Nothing is dealt before `reset()`.

    variant      The options of the game that differ from their default, such as
                 {"players": 3, "ranks": 4}.
    seed         A whole number below 2^64. The same seed deals the same games. Without one, the
                 operating system chooses, and `seed` of the environment says what it chose.
    origin       "training" or "evaluation": what the games are for. The same seed deals different
                 cards for each, so that no model is judged by games it was trained on.
    first_env    The number of this table, to split one seed among several programs.
    first_game   The number of the first game, to go on after an earlier run.
    """
    return Env(*_set_up(game_id, 1, variant, seed, origin, first_env, first_game))


def _set_up(game_id, tables, variant, seed, origin, first_env, first_game):
    if not isinstance(variant, Mapping | None):
        raise ValueError(f"variant is {variant!r}, but must be a mapping such as "
                         '{"players": 3, "ranks": 4}')
    options = dict(variant or {})
    if origin not in ORIGINS:
        raise ValueError(f'origin is {origin!r}, but must be "training" or "evaluation"')
    first_env = checked("first_env", first_env, 0, 2**32 - tables)
    first_game = checked("first_game", first_game, 0, 2**48 - 1)

    def start(seed):
        seed = secrets.randbits(64) if seed is None else checked("seed", seed, 0, 2**64 - 1)
        return seed, Tables(str(game_id), options, tables, [seed], origin, first_env, first_game)

    return start, seed, origin, first_env, first_game
