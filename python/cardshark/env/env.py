"""The environments. The engine plays; nothing here knows a game or a rule."""

from cardshark.env.step import Step, VecStep
from cardshark.env.whole import whole
from cardshark.errors import IllegalActionError

NOT_DEALT = "no game has been dealt yet. Call reset() first"
OVER = "the game is over. Call reset() to deal the next one"
INTERRUPTED = ("an earlier call was interrupted or still runs, so the tables may show something you "
               "have not seen. Call reset() to go on with new games")


class _Environment:
    """What one table and many have in common."""

    def __init__(self, spec, start, seed, origin, first_env, first_game):
        self.spec = spec
        self._start = start  # checks a seed and sets up tables with it
        self.seed, self._tables = start(seed)
        self.origin, self.first_env, self.first_game = origin, first_env, first_game
        # Why step() is refused now. The tables then hold a game that nobody has seen yet.
        self._waiting = NOT_DEALT
        self._now = []  # the tables, for the last step of a VecEnv

    def _deal(self, seed):
        """What deals the next game. It goes through `_moving`, which every public method calls."""
        if seed is not None:
            if self.first_game:
                raise ValueError(f"reset(seed={seed}) would go back to game 0, but this environment "
                                 f"began at game {self.first_game}. Call reset() for the next game, "
                                 "or make a new environment")
            self.seed, self._tables = self._start(seed)
            self._waiting = NOT_DEALT
        unseen = self._waiting in (NOT_DEALT, OVER)
        return self._tables.observe if unseen else self._tables.deal_again

    def _moving(self, call, *arguments):
        """Runs a call that moves the tables. Until its step is made, a step is refused, because
        after Ctrl-C the caller would act in a state that nobody has seen. The last step of a
        VecEnv loses its tables for the same reason: it would give keys of other games."""
        waiting, self._waiting = self._waiting, INTERRUPTED
        tables = self._now.copy()
        self._now.clear()
        try:
            return call(*arguments)
        except Exception:  # Nothing moved, or the tables say themselves that they are broken.
            self._waiting = waiting
            self._now += tables
            raise


class Env(_Environment):
    """One table. `make` sets it up.

    `spec` says what is played, as a `GameSpec`. `seed` is the seed in use, also if cardshark chose
    it. With `spec`, `origin`, `first_env` and `first_game`, it says which games are dealt: write all
    of them down with a result.
    """

    def reset(self, seed=None) -> Step:
        """Deal the next game and return its first step. A game still running is dropped.

        With a seed: start again at game 0 of that seed. This is refused if `first_game` is not 0.
        """
        return self._step(self._moving(self._deal(seed)))

    def step(self, action) -> Step:
        """Carry out the action of the seat that decides, and return what follows.

        After the end of a game, call `reset()`. An illegal action raises an `IllegalActionError`,
        and the game does not move. After Ctrl-C in here, call `reset()`.
        """
        if self._waiting:
            raise RuntimeError(self._waiting)
        number = whole(action)
        if number is None:
            raise ValueError(f"action is {action!r}, but must be a whole number")
        try:
            columns = self._moving(self._tables.step, [number])
        except IllegalActionError as e:
            raise IllegalActionError(None, None, e.seat, e.action, e.name, e.legal_actions) from None
        return self._step(columns)

    def _step(self, columns):
        del columns["env_id"]
        row = {name: column[0] if column.ndim > 1 else column.item() for name, column in columns.items()}
        over = row["terminated"] or row["truncated"]
        if over:  # The table already shows the next game. It is hidden until reset().
            row["observation"][...], row["action_mask"][...] = 0, False
            row |= {"current_player": None, "game_number": None}
            key, legal = None, {}
        else:
            (key,), (legal,) = self._tables.info_state_key(), self._tables.legal_actions()
        step = Step(**row, info_state_key=key, info={"legal_actions": legal})
        self._waiting = OVER if over else None
        return step


class VecEnv(_Environment):
    """Tables that play the same game side by side. `make_vec` sets them up.

    `num_envs` is their number. The other fields are those of `Env`.
    """

    def __init__(self, num_envs, *common):
        super().__init__(*common)
        self.num_envs = num_envs

    def reset(self, seed=None) -> VecStep:
        """Deal a new game at every table and return the first step.

        Games still running are dropped and never reported, which favours short games in an average.
        With a seed: start again at game 0 of that seed. This is refused if `first_game` is not 0.
        """
        return self._show(self._moving(self._deal(seed)))

    def step(self, actions) -> VecStep:
        """Carry out one action for each row of the last step, and return what follows.

        Where a game ends, the next one is dealt at once. `actions` are whole numbers: an array, a
        list, or a PyTorch tensor in main memory. If one of them is illegal, an `IllegalActionError`
        names it, and no table moves. After Ctrl-C in here, call `reset()`.
        """
        if self._waiting:
            raise RuntimeError(self._waiting)
        return self._show(self._moving(self._tables.step, actions))

    def _unfinished(self) -> dict:
        """The game at each table and the actions in it so far, for a checkpoint of a training run.

        With the seed, it gives away every hand. Refused after an interrupted call, because the tables
        may then hold a step that nobody has seen.
        """
        if self._waiting:
            raise RuntimeError(self._waiting)
        return self._tables.unfinished()

    def _go_on(self, unfinished) -> VecStep:
        """Put new tables with these games in the place of the old ones, for an environment that was
        set up like the one that gave them. Returns its last step again, without what that step ended.

        If a game cannot be rebuilt, a `ValueError` says so. After any error, nothing has changed.
        """
        if unfinished is None:  # it would deal new games
            raise ValueError("there are no games to go on with")
        _, tables = self._start(self.seed, unfinished)
        columns = self._moving(tables.observe)
        self._tables = tables
        return self._show(columns)

    def _show(self, columns):
        step, self._waiting = VecStep(**columns), None
        step._now = self._now = [self._tables]
        return step
