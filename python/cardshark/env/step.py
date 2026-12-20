"""What an environment returns."""

from dataclasses import dataclass

import numpy as np


class _Named:
    """Read by its names only, so that a later version can add one."""

    def __iter__(self):
        raise TypeError("a step cannot be unpacked. Use its names: step.observation, step.rewards, "
                        "step.terminated")


@dataclass(eq=False)
class Step(_Named):
    """What one table shows after `reset()` or `step()`.

    The arrays are yours: cardshark never changes them. S is the number of seats, A that of actions.

    observation         What the deciding seat knows, as numbers for a model. float32.
    action_mask         (A,) True for each action that is legal now.
    current_player      The seat that decides now, or None after the end, so check `terminated` first.
    rewards             (S,) What each seat won or, if negative, lost through this step, in chips or
                        points. Larger is better for every seat. float32.
    reward_units        (S,) The same as whole numbers: rewards = reward_units / spec.units_per_point.
    terminated          True if this step ended the game by its rules.
    truncated           True if this step cut the game off before its end, which no game does yet.
    final_observation   (S, ...) What each seat knew when the game ended, and zeros before that.
    final_game_number   The number of the game that this step ended, or -1.
    game_number         The number of the game, or None after the end.
    info_state_key      A key (bytes) that is equal exactly when the deciding seat has seen the same.
    info                Words for people: info["legal_actions"] is a dict such as {"check": 1, "bet": 3}.

    A reward may come before the end, so add up those of all steps. Partners get equal rewards, so
    adding theirs counts twice. After the end nobody decides: `observation` is zeros, no action is
    legal, and `info_state_key` is None.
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
