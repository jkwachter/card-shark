"""The environments. The engine plays; nothing here knows a game or a rule."""

from cardshark.env.step import Step
from cardshark.env.whole import whole
from cardshark.errors import IllegalActionError

NOT_DEALT = "no game has been dealt yet. Call reset() first"
OVER = "the game is over. Call reset() to deal the next one"


class _Environment:
    """What one table and many have in common."""

    def __init__(self, start, seed, origin, first_env, first_game):
        self._start = start  # checks a seed and sets up tables with it
        self.seed, self._tables = start(seed)
        self.origin, self.first_env, self.first_game = origin, first_env, first_game
        # Why step() is refused now. The tables then hold a game that nobody has seen yet.
        self._waiting = NOT_DEALT

    def _deal(self, seed):
        if seed is not None:
            if self.first_game:
                raise ValueError(f"reset(seed={seed}) would go back to game 0, but this environment "
                                 f"began at game {self.first_game}. Call reset() for the next game, "
                                 "or make a new environment")
            self.seed, self._tables = self._start(seed)
            self._waiting = NOT_DEALT
        columns = self._tables.observe() if self._waiting else self._tables.deal_again()
        self._waiting = None
        return columns


class Env(_Environment):
    """One table. `make` sets it up.

    seed        The seed in use, also if cardshark chose it. Changes with `reset(seed=...)`.
    origin, first_env, first_game
                What was given to `make`. With `seed`, they say which games are dealt, so write
                them down with a result.
    """

    def reset(self, seed=None) -> Step:
        """Deal the next game and return its first step.

        With a seed: start again at game 0 of that seed. This is refused if `first_game` is not 0.
        """
        return self._step(self._deal(seed))

    def step(self, action) -> Step:
        """Carry out the action of the seat that decides, and return what follows.

        After the end of a game, call `reset()`. An illegal action raises an `IllegalActionError`,
        and the game does not move.
        """
        if self._waiting:
            raise RuntimeError(self._waiting)
        number = whole(action)
        if number is None:
            raise ValueError(f"action is {action!r}, but must be a whole number")
        try:
            columns = self._tables.step([number])
        except IllegalActionError as e:
            raise IllegalActionError(None, None, e.seat, e.action, e.name, e.legal_actions) from None
        return self._step(columns)

    def _step(self, columns):
        del columns["env_id"]
        row = {name: column[0] if column.ndim > 1 else column.item() for name, column in columns.items()}
        if row["terminated"] or row["truncated"]:
            # The table already shows the next game. It is hidden until reset().
            self._waiting = OVER
            row["observation"][...], row["action_mask"][...] = 0, False
            row |= {"current_player": None, "game_number": None}
            key, legal = None, {}
        else:
            (key,), (legal,) = self._tables.info_state_key(), self._tables.legal_actions()
        return Step(**row, info_state_key=key, info={"legal_actions": legal})
