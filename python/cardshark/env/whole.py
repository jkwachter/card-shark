"""Whole numbers, as users write them."""

import operator


def whole(value) -> int | None:
    """A whole number of Python, NumPy or PyTorch as an `int`. None for all else, also for True."""
    if isinstance(value, bool) or str(getattr(value, "dtype", "")).endswith("bool"):
        return None
    try:
        return operator.index(value)
    except TypeError:
        return None


def checked(name, value, least, most, why="") -> int:
    """The same, between two limits. `name` is what the user calls it."""
    number = whole(value)
    if number is None or not least <= number <= most:
        raise ValueError(f"{name} is {value!r}, but must be a whole number from {least} to {most}{why}")
    return number
