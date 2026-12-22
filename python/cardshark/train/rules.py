"""Stopping rules: when a training run is done.

A rule is plain data, and its answer follows from the looks alone. It holds no clock, no file and no
random number, so a resumed run is judged like one that never stopped. The Trainer calls the methods
`check`, `limits`, `needs` and `met` of a rule, and `rule_from_dict`; they are not for users.
"""

import math
from dataclasses import dataclass
from numbers import Real

from cardshark.env.whole import whole
from cardshark.solver import _tree, _two_zero_sum, _unfit


class StoppingRule:
    """What all stopping rules have in common. `a | b` stops when one of them is met, `a & b` when both are."""

    def __or__(self, other):
        return AnyOf((self, other)) if isinstance(other, StoppingRule) else NotImplemented

    def __and__(self, other):
        return AllOf((self, other)) if isinstance(other, StoppingRule) else NotImplemented

    def __bool__(self):
        raise TypeError('a stopping rule is neither true nor false. Write a | b for "or" and a & b for "and"; '
                        'Python\'s own "or" and "and" would drop one of the two')

    def to_dict(self) -> dict:
        """The rule as plain data, such as {"step_limit": {"steps": 1000}}."""
        return {_KIND[type(self)]: dict(vars(self))}

    def check(self, spec):
        """Raises if the game does not suit the rule."""

    def limits(self) -> tuple[int | None, float | None]:
        """The steps and the seconds after which the rule is surely met; None where it names no such limit."""
        return None, None

    def needs(self, number) -> dict[str, float]:
        """The figures to measure at look `number`, each with the error that its measurement may spend.

        An exact figure spends 0. A figure measured by playing games will spend a share: all of them
        together at most 5% / ((number + 1) * (number + 2)), which adds up to 5% over a run of any
        length, however often the rule is changed.
        """
        return {}

    def met(self, looks) -> tuple["StoppingRule", ...]:
        """The simple rules that are met at the last of `looks`, which holds all looks so far; or ().
        Those joined by `&` are named only if all of them are met."""
        return (self,) if self._holds(looks) else ()


@dataclass(frozen=True)
class ExploitabilityAtMost(StoppingRule):
    """Stop when the exploitability is at most `limit`, in chips per game.

    It is measured exactly at each look, over the whole game tree: see `exploitability`. So it needs a
    two-player zero-sum game small enough for `solve`.
    """

    limit: float

    def __post_init__(self):
        limit = _number(self.limit)
        if limit is None or limit <= 0:
            raise ValueError(f"limit is {self.limit!r}, but must be a number above 0, in chips per game")
        object.__setattr__(self, "limit", limit)

    def __str__(self):
        return f"exploitability at most {self.limit:.12g}"

    def check(self, spec):
        tree = _tree(spec)
        if not _two_zero_sum(spec):
            raise ValueError(f"ExploitabilityAtMost needs a two-player zero-sum game, but {tree.name} {_unfit(spec)}. "
                             "Use StepLimit or TimeLimit")

    def needs(self, number):
        return {"exploitability": 0.0}

    def _holds(self, looks):
        look = looks[-1]
        if "exploitability" not in look.figures:  # the run went on under another rule: the next look has it
            return False
        value = float(look.figures["exploitability"])
        if value != value:
            raise ValueError(f"exploitability is nan at look {look.number}, so the stopping rule cannot be judged")
        return value <= self.limit


@dataclass(frozen=True)
class StepLimit(StoppingRule):
    """Stop at the first look with at least this many steps, counted over all tables.

    One step is one decision at one table. Rules are judged only at looks, so a run may pass the limit
    by up to one look.
    """

    steps: int

    def __post_init__(self):
        steps = whole(self.steps)
        if steps is None or steps < 1:
            raise ValueError(f"steps is {self.steps!r}, but must be a whole number of at least 1")
        object.__setattr__(self, "steps", steps)

    def __str__(self):
        return f"{self.steps:,} step{'' if self.steps == 1 else 's'}"

    def limits(self):
        return self.steps, None

    def _holds(self, looks):
        return looks[-1].steps >= self.steps


@dataclass(frozen=True, init=False)
class TimeLimit(StoppingRule):
    """Stop at the first look after this much work. The parts add up: `TimeLimit(hours=1, minutes=30)`.

    Pauses between an interrupted run and its resumption do not count. The limit decides where a run
    ends, never what it computes until then; but two runs with one seed may end at different looks.
    """

    seconds: float

    def __init__(self, *, seconds=0, minutes=0, hours=0):
        total = 0.0
        for name, value, worth in ("seconds", seconds, 1), ("minutes", minutes, 60), ("hours", hours, 3600):
            number = _number(value)
            if number is None or number < 0:
                raise ValueError(f"{name} is {value!r}, but must be a number of at least 0")
            total += number * worth
        if not 0 < total < math.inf:
            raise ValueError("TimeLimit needs a time above 0, such as TimeLimit(minutes=10)")
        object.__setattr__(self, "seconds", total)

    def __str__(self):
        return f"{self.seconds:.12g} s"

    def limits(self):
        return None, self.seconds

    def _holds(self, looks):
        return looks[-1].seconds >= self.seconds


@dataclass(frozen=True)
class _Joined(StoppingRule):
    """Several rules as one. Rules of the same kind inside it are taken apart: a | (b | c) has three."""

    rules: tuple[StoppingRule, ...]

    def __post_init__(self):
        kind, flat = type(self), []
        for place, rule in enumerate(self.rules):
            checked_rule(f"rules[{place}]", rule)
            flat += rule.rules if type(rule) is kind else (rule,)
        if not flat:
            raise ValueError(f"{kind.__name__} needs at least one stopping rule")
        object.__setattr__(self, "rules", tuple(flat))

    def __str__(self):
        return f" {self._word} ".join(f"({rule})" if isinstance(rule, _Joined) else str(rule) for rule in self.rules)

    def to_dict(self):
        return {_KIND[type(self)]: [rule.to_dict() for rule in self.rules]}

    def check(self, spec):
        for rule in self.rules:
            rule.check(spec)

    def limits(self):
        steps, seconds = zip(*(rule.limits() for rule in self.rules), strict=True)
        return self._limit(steps), self._limit(seconds)

    def needs(self, number):
        return {key: share for rule in self.rules for key, share in rule.needs(number).items()}

    def met(self, looks):
        # Every part is judged, also when the first has already decided.
        parts = [rule.met(looks) for rule in self.rules]
        return tuple(dict.fromkeys(rule for part in parts for rule in part)) if self._enough(map(len, parts)) else ()


class AnyOf(_Joined):
    """Stop at the first look that meets one of the rules (`a | b`)."""

    _word, _enough = "or", staticmethod(any)

    @staticmethod
    def _limit(parts):
        return min((part for part in parts if part is not None), default=None)


class AllOf(_Joined):
    """Stop at the first look that meets all of the rules (`a & b`)."""

    _word, _enough = "and", staticmethod(all)

    @staticmethod
    def _limit(parts):
        return None if None in parts else max(parts)


_KIND = {ExploitabilityAtMost: "exploitability_at_most", StepLimit: "step_limit", TimeLimit: "time_limit",
         AnyOf: "any_of", AllOf: "all_of"}


def rule_from_dict(data) -> StoppingRule:
    """The rule that `to_dict` wrote."""
    (name, content), = data.items()
    kind = next((kind for kind, known in _KIND.items() if known == name), None)
    if kind is None:
        raise ValueError(f'this version of cardshark knows no stopping rule "{name}"')
    return kind(**content) if isinstance(content, dict) else kind(tuple(map(rule_from_dict, content)))


def checked_rule(name, value) -> StoppingRule:
    """`value`, if it is a stopping rule. `name` is what the user calls it."""
    if not isinstance(value, StoppingRule):
        raise ValueError(f"{name} is {value!r}, but must be a stopping rule, such as ExploitabilityAtMost(0.05) or "
                         "StepLimit(1_000_000)")
    return value


def WinRateAtLeast(*given, **named):
    """Planned: stop when the policy surely wins often enough against another agent. Refused for now."""
    raise _planned("WinRateAtLeast")


def Plateau(*given, **named):
    """Planned: stop when training no longer improves the policy. Refused for now."""
    raise _planned("Plateau")


def _planned(name):
    return ValueError(f"{name} is planned but not available yet. Use ExploitabilityAtMost, StepLimit or TimeLimit")


def _number(value) -> float | None:
    """A finite real number of Python or NumPy as a `float`. None for all else, also for True."""
    if isinstance(value, bool) or not isinstance(value, Real):
        return None
    try:
        number = float(value)
    except OverflowError:  # a whole number above 1e308
        return None
    return number if math.isfinite(number) else None
