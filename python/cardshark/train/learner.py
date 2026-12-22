"""What a training method offers, and what it is given."""

from dataclasses import dataclass
from typing import Protocol

import numpy as np

from cardshark.env.spec import GameSpec


class Learner(Protocol):
    """Your training method: it receives batches of games and improves its policy.

    A learner may also have `on_start(context)`. It is called once, before anything else, also in a
    resumed run, with a `TrainingContext`. The order is `on_start`, in a resumed run
    `load_state_dict`, `policy`; then again and again `observe`, `update`, `policy`. If the run goes
    on after a call of `on_evaluate`, `policy` is asked once more, because the call may have changed the
    learner.
    """

    def observe(self, batch):
        """Receive the batch: the last steps at every table."""

    def update(self) -> dict:
        """Learn from it, and return numbers for `look.metrics`, such as `{"loss": 0.3}`."""

    def policy(self):
        """The policy as it is now. It must not change when the learner learns on: copy, or make new
        arrays."""

    def state_dict(self) -> dict:
        """Everything that decides how the learner goes on, its options included.

        A dict with str or int keys. Its values are NumPy arrays and scalars of numbers or bools, int,
        float, bool, str, None, and lists, tuples and dicts of these. Put your random generator in it:
        `rng.bit_generator.state`. An array that stands twice comes back as one, so never put in one
        array for two that are separate. Two views or copies of one memory come back as two: join them
        again in `load_state_dict`. It is asked for only with a `checkpoint_dir`.
        """

    def load_state_dict(self, state):
        """Take back what `state_dict` gave. Called after `on_start`, only in a resumed run."""


@dataclass(frozen=True)
class TrainingContext:
    """What a learner may know before it starts.

    spec           The `GameSpec`: shapes, actions and seats.
    num_envs       How many tables play side by side.
    steps_per_env  How many steps each table plays before each update.
    max_steps      The steps, over all tables, after which the stopping rule surely ends the run; None
                   if it names no such limit. A learner that anneals over it reaches zero and not less.
    max_seconds    The same for time. Not repeatable: a run may pass it by up to one look.
    """

    spec: GameSpec
    num_envs: int
    steps_per_env: int
    max_steps: int | None = None
    max_seconds: float | None = None


@dataclass(eq=False)
class Batch:
    """The last T steps at N tables, as arrays with one row for each step and one column for each table.

    For training only: together its rows show several hands, also of games that are still running.
    Everything at [t, n] belongs to one decision and what followed from it. Fields with the name of
    one in `VecStep` mean the same, except that `rewards`, `terminated` and `truncated` stand beside
    the action that caused them. S is the number of seats, A of actions. The arrays are yours.

    observation, action_mask, current_player
                    (T, N, ...) What the deciding seat knew, what was legal, and which seat it was.
    action          (T, N) What it chose. int64.
    rewards         (T, N, S) What each seat won through this action. float32.
    terminated, truncated
                    (T, N) True if this action ended the game by its rules, or cut it off. No game is
                    cut off yet; one that is will count as finished, with `returns` only up to the cut.
    returns         (T, N) What the deciding seat won from this action to the end of the game, not
                    discounted. NaN where the end lies outside the batch. float32.
    finished        (T, N) True where the end lies inside the batch, so that `returns` is a number.
    final_observation_all_seats
                    (F, S, ...) What every seat knew at the end of each finished game. Row f belongs to
                    row f of `np.argwhere(terminated | truncated)`. Never shown to an agent.
    policy_id       (T, N) Who acted: 0 is your learner. Learn from the rows with 0 only.
    policy_version  (T, N) How many updates that policy had seen.
    env_id          (N,) The number of each table.

    Learning from all finished rows is biased: an action that ends its game always has a finished row,
    others do not. This shifts what is learned, the more the smaller T is. The first T - L + 1 rows are
    free of it, because they are always finished. L is the most decisions in one game: 3 in Kuhn for
    two, 5 for three, 8 in Leduc.

    The next row of a table is usually the decision of another seat, or of the next game. So the value
    at [t + 1, n] is not the next value of the seat at [t, n].
    """

    observation: np.ndarray
    action_mask: np.ndarray
    current_player: np.ndarray
    action: np.ndarray
    rewards: np.ndarray
    terminated: np.ndarray
    truncated: np.ndarray
    returns: np.ndarray
    finished: np.ndarray
    final_observation_all_seats: np.ndarray
    policy_id: np.ndarray
    policy_version: np.ndarray
    env_id: np.ndarray
