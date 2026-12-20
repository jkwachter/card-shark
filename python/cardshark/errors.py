"""The errors that carry parts a program can use."""


class IllegalActionError(ValueError):
    """An action that the rules do not allow now. Nothing has moved."""

    def __init__(self, index, env_id, seat, action, name, legal_actions):
        # Exceptions are pickled through their arguments, so all go there.
        super().__init__(index, env_id, seat, action, name, legal_actions)
        self.index = index
        self.env_id = env_id
        self.seat = seat
        self.action = action
        self.name = name
        self.legal_actions = legal_actions

    def __str__(self):
        which, rest = ("action", "The game has not moved")
        if self.index is not None:
            which, rest = (f"actions[{self.index}]", "No table has moved")
        *most, last = [f"{number} ({word})" for word, number in self.legal_actions.items()]
        legal = f"{', '.join(most)} or {last}" if most else last
        return (f"{which} is {self.action} ({self.name or 'no such action'}), "
                f"but seat {self.seat} may only choose {legal} now. {rest}")


class BuffersExhausted(RuntimeError):
    """So many arrays of earlier steps are still held that no memory is left for another step. Nothing has moved."""
