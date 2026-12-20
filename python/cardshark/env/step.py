"""What an environment returns."""

from dataclasses import dataclass
from functools import cached_property

import numpy as np

from cardshark.errors import StaleStepError


class _Named:
    """Read by its names only, so that a later version can add one."""

    def __iter__(self):
        raise TypeError("a step cannot be unpacked. Use its names: step.observation, step.rewards, "
                        "step.terminated")


@dataclass(eq=False)
class Step(_Named):
    """What one table shows after `reset()` or `step()`.

    The fields are those of `VecStep` without the axis of rows and without `env_id`.
    `env.step(step.info["legal_actions"]["bet"])` plays a word. The arrays are yours: cardshark
    never changes them.

    After the end of a game nobody decides. `observation` is then zeros, no action is legal, and
    `current_player`, `game_number` and `info_state_key` are None, so check `terminated` first.
    """

    observation: np.ndarray
    action_mask: np.ndarray
    current_player: int | None
    rewards: np.ndarray
    reward_units: np.ndarray
    terminated: bool
    truncated: bool
    final_observation: np.ndarray
    final_game_number: int
    game_number: int | None
    info_state_key: bytes | None
    info: dict


@dataclass(eq=False)
class VecStep(_Named):
    """What all tables show after `reset()` or `step()`, in one row for each table.

    A row is finished if `terminated` or `truncated` is true. Its table has already dealt the next
    game. The fields marked * then belong to the old game, all others to the next one. So
    `rewards[i, current_player[i]]` credits the wrong seat: read `current_player` before the step
    that earns the reward. N is the number of rows, S of seats, A of actions.

    observation         (N, ...) What the deciding seat knows, as numbers for a model. float32.
    action_mask         (N, A) True for each action that is legal now.
    current_player      (N,) The seat that decides now; in a finished row, a seat of the next game.
    rewards *           (N, S) What each seat won or, if negative, lost through this step, in chips
                        or points. Larger is better for every seat. float32.
    reward_units *      (N, S) The same in whole numbers: rewards = reward_units / spec.units_per_point.
    terminated *        (N,) True if this step ended the game by its rules.
    truncated *         (N,) True if this step cut the game off before its end. No game does that yet.
    final_observation * (N, S, ...) What each seat knew when the game ended, and zeros where no game
                        ended. Unlike `observation`, it has an entry for every seat.
    final_game_number * (N,) The number of the game that this step ended, and -1 where none ended.
    env_id              (N,) The table this row belongs to, from 0. With one seed,
                        `make(..., first_env=first_env + env_id)` plays its games.
    game_number         (N,) The number of the game that `observation` shows.

    A reward may come before the end of a game, so add up those of all its steps. The arrays are yours:
    cardshark never changes them. Each has memory of its own, so keep the fields you need and not the
    whole step.
    """

    observation: np.ndarray
    action_mask: np.ndarray
    current_player: np.ndarray
    rewards: np.ndarray
    reward_units: np.ndarray
    terminated: np.ndarray
    truncated: np.ndarray
    final_observation: np.ndarray
    final_game_number: np.ndarray
    env_id: np.ndarray
    game_number: np.ndarray

    @cached_property
    def info_state_key(self) -> list[bytes]:
        """For each row, a key that is equal exactly when the deciding seat has seen the same.

        It names neither the game nor its options, so store both beside it. It is
        computed when you first read it, which must be before the next `step()` or `reset()`.
        """
        return self._ask().info_state_key()

    @cached_property
    def info(self) -> dict:
        """Words for people. `info["legal_actions"][i]` is a dict such as {"check": 1, "bet": 3}.

        It is computed when you first read it, like `info_state_key`.
        """
        return {"legal_actions": self._ask().legal_actions()}

    def _ask(self):
        """The tables, if they still show this step. VecEnv sets `_now` and empties it."""
        if "_now" not in vars(self):
            raise StaleStepError("this is a copy of a step, so its info_state_key and info cannot be "
                                 "computed. Read them before copying; once read, they are copied too")
        if not self._now:
            raise StaleStepError("the tables of this step have moved on, so its info_state_key and info "
                                 "cannot be computed any more. Read them before the next step() or "
                                 "reset(); once read, they stay")
        return self._now[0]

    def __getstate__(self):
        return {name: value for name, value in vars(self).items() if name != "_now"}
