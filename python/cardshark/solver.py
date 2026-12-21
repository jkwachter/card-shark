"""Exact solving of small games: tabular solvers, best response, NashConv and exploitability."""

from collections.abc import Mapping
from dataclasses import dataclass, replace
from functools import cache, partial
from numbers import Real

import numpy as np

from cardshark import _native
from cardshark.env.spec import GameSpec, read
from cardshark.env.whole import checked, whole

RUNNING, KNOWN = _native.algorithms()


@dataclass(frozen=True)
class Evaluation:
    """One figure about a policy. `float(evaluation)` gives `value`; rely on the fields, not on `str`.

    value       The figure, in `unit`.
    unit        "chips_per_game" in Kuhn and Leduc: a game is one deal, as `return_bounds_units`
                counts it; the value is in chips, already divided by `spec.units_per_point`.
    measure     "policy_value", "response_value", "gain", "nash_conv" or "exploitability".
    seat        The seat the figure belongs to; None for nash_conv and exploitability.
    exact       True if computed over the whole game tree.
    algorithm   The solver that made the measured policy; None for a policy made otherwise.
    iterations  How many iterations that solver ran.
    """

    value: float
    unit: str
    measure: str
    seat: int | None
    exact: bool
    algorithm: str | None
    iterations: int | None

    def __float__(self):
        return self.value

    def __str__(self):
        seat = "" if self.seat is None else f" for seat {self.seat}:"
        made = "" if self.algorithm is None else (f", of the average policy of {self.algorithm} "
                                                  f"after {self.iterations} iterations")
        return (f"{self.measure.replace('_', ' ')}{seat} {self.value:.6g} "
                f"{self.unit.replace('_', ' ')} ({'exact' if self.exact else 'estimate'}){made}")


@dataclass(frozen=True)
class BestResponse:
    """What one seat can win at most against a policy that every other seat follows.

    seat            The seat that responds.
    response_value  What the seat wins on average with its best response.
    policy_value    What the seat wins on average when every seat follows the policy.
    gain            `response_value - policy_value`: what the seat gains by deviating.
    """

    seat: int
    response_value: Evaluation
    policy_value: Evaluation
    gain: Evaluation


@dataclass(frozen=True, eq=False)
class Solution:
    """What `solve` found.

    average_policy  The average strategy over all iterations, which is what approaches an equilibrium.
    algorithm       The algorithm as given.
    iterations      How many iterations ran; fewer than asked if `target` was reached.
    seed            The seed in use; None for algorithms without random numbers.
    values          What each seat wins on average when every seat follows `average_policy`.
    nash_conv       NashConv of `average_policy`.
    exploitability  Exploitability of `average_policy`; None unless the game is two-player zero-sum.
    """

    average_policy: "TabularPolicy"
    algorithm: str
    iterations: int
    seed: int | None
    values: tuple[Evaluation, ...]
    nash_conv: Evaluation
    exploitability: Evaluation | None


class TabularPolicy:
    """A probability for every action at every information state of a game, with the key of each row.

    An information state is everything a seat has seen when it decides; `step.info_state_key` names
    it. Row i belongs to `keys[i]`. Row numbers may change between versions of cardshark; keys do
    not. So store and look up by key, never by row number. The arrays are read-only.

    spec    A GameSpec, from `env.spec` or `policy.spec`.
    keys    Every information state of the game where a seat decides, each once, in any order.
    probs   Shape (I, A): row j belongs to the key given at place j.
    algorithm, iterations, seed    How the policy was made, if a solver made it.

    It checks everything once, copies the arrays, sorts the keys and moves the rows of `probs` with
    them. Rows are kept as given, not normalised. To change a policy: copy `probs`, change the copy,
    and make a new policy. A pickled policy is checked again when it is loaded. Policies are equal
    only to themselves: compare their arrays with `np.array_equal`.
    """

    def __init__(self, spec, keys, probs, *, algorithm=None, iterations=None, seed=None):
        if not isinstance(spec, GameSpec):
            raise ValueError(f"spec is {spec!r}, but must be a GameSpec, such as env.spec or "
                             "policy.spec")
        tree, order, seen = _tree(spec), [], {}
        for j, key in enumerate(keys):
            if not isinstance(key, bytes):
                raise ValueError(f"keys[{j}] is {key!r}, but must be bytes, such as "
                                 "step.info_state_key")
            if key not in tree.rows:
                raise ValueError(f"keys[{j}] is no information state of {tree.name} where a seat "
                                 "decides. Keys come from step.info_state_key, or from a policy of "
                                 "the same game")
            if key in seen:
                raise ValueError(f"keys[{j}] repeats keys[{seen[key]}], but each key may appear "
                                 "only once")
            seen[key] = j
            order.append(tree.rows[key])
        if len(order) < len(tree.keys):
            missing = [key for key in tree.keys if key not in seen]
            more = f", and {len(missing) - 1} more" if len(missing) > 1 else ""
            raise ValueError(f"the policy has {len(order)} keys, but {tree.name} has "
                             f"{len(tree.keys)} information states. Missing: key "
                             f"{missing[0].hex()}{more}")
        self.probs = _rows(np.array(probs), tree, order, spec.action_spec.names)
        self.spec, self.keys, self.legal, self._tree = spec, tree.keys, tree.legal, tree
        self.algorithm = None if algorithm is None else _algorithm(algorithm)
        self.iterations = None if iterations is None else _iterations(iterations)
        self.seed = None if seed is None else checked("seed", seed, 0, 2**64 - 1)

    @classmethod
    def uniform(cls, game_id, variant=None) -> "TabularPolicy":
        """The policy that chooses each legal action with the same probability."""
        tree = _tree(_spec(game_id, variant))
        return cls(tree.spec, tree.keys, tree.legal / tree.legal.sum(axis=1, keepdims=True))

    def row(self, key) -> int:
        """The row number of a key, such as `step.info_state_key`.

        The key must come from a table of the policy's own game: keys of different games can be equal.
        """
        if key is None:
            raise ValueError("key is None, which a step has after the end of a game. Check "
                             "terminated first")
        if not isinstance(key, bytes) or key not in self._tree.rows:
            raise KeyError(f"no row for this key: it is no information state of {self._tree.name} "
                           "where a seat decides")
        return self._tree.rows[key]

    def __len__(self):
        return len(self.keys)

    def __reduce__(self):
        made = {"algorithm": self.algorithm, "iterations": self.iterations, "seed": self.seed}
        return partial(TabularPolicy, **made), (self.spec, self.keys, self.probs)


def solve(game_id, algorithm, *, iterations, variant=None, target=None, seed=None) -> Solution:
    """Compute an approximate equilibrium of a game such as "leduc" with a tabular solver, and return
    its average policy.

    The algorithm has no default, so the same call gives the same policy in every later version. The
    average policy, not the last iterate, is what converges. With three seats the solver runs, but
    nothing guarantees that it approaches an equilibrium: read `nash_conv` of the result. Other
    Python threads run during a solve; Ctrl-C stops it within about 0.1 s and keeps nothing.

    algorithm   "cfr+" or "dcfr". Each name fixes the method and its parameters for good.
    iterations  How many iterations at most, at least 1.
    variant     As in `make`.
    target      None, or stop at the first check whose exploitability is at most `target`, in chips
                per game. Checked after every 100th iteration and after the last. Checking draws no
                random numbers and changes no iterate. Two-player zero-sum games only.
    seed        Only for algorithms that draw random numbers; none of those runs yet.
    """
    spec = _spec(game_id, variant)
    tree, algorithm, iterations = _tree(spec), _algorithm(algorithm), _iterations(iterations)
    if target is not None:
        if isinstance(target, bool) or not isinstance(target, Real) or not target > 0:
            raise ValueError(f"target is {target!r}, but must be a number above 0, in chips per game")
        if not _two_zero_sum(spec):
            raise ValueError(f"target is an exploitability, which only two-player zero-sum games "
                             f"have, but {tree.name} has {spec.num_seats} seats. Give iterations "
                             "alone, then read nash_conv of the result")
        target = float(target)
    if seed is not None:
        seed = checked("seed", seed, 0, 2**64 - 1)
        raise ValueError(f"seed is {seed}, but {algorithm} uses no random numbers, so it would "
                         "change nothing. Leave seed out")
    probs, done = _native.solve(tree.handle, algorithm, iterations, target)
    probs = np.frombuffer(probs, np.float64).reshape(tree.legal.shape)
    policy = TabularPolicy(spec, tree.keys, probs, algorithm=algorithm, iterations=done)
    conv = nash_conv(policy)
    return Solution(policy, algorithm, done, None, tuple(_evaluate(policy, "values")), conv,
                    _halve(conv) if _two_zero_sum(spec) else None)


def best_response(policy, seat) -> BestResponse:
    """What one seat can win at most against a policy that every other seat follows.

    Exact: the whole game tree is evaluated. Among actions of equal value it takes the lowest number.
    The tree of each spec is built once and shared.
    """
    _check(policy)
    seats, number = policy.spec.num_seats, whole(seat)
    if number is None or not 0 <= number < seats:
        raise ValueError(f"seat is {seat!r}, but must be {_or(range(seats))}: {policy._tree.name} "
                         f"has {seats} seats")
    return BestResponse(number, *_evaluate(policy, "best_response", number))


def nash_conv(policy) -> Evaluation:
    """The sum over all seats of what each could gain by changing only its own strategy, in chips per
    game; 0 at an equilibrium, up to rounding. Defined for any number of seats.
    """
    _check(policy)
    return _evaluate(policy, "nash_conv")[0]


def exploitability(policy) -> Evaluation:
    """How much a best response gains against this policy, beyond what following the policy gives,
    averaged over the two seats, in chips per game; 0 for an equilibrium.

    It equals `nash_conv / 2`, as in OpenSpiel. It is defined for two-player zero-sum games only;
    otherwise use `nash_conv`.
    """
    _check(policy)
    if not _two_zero_sum(policy.spec):
        raise ValueError(f"exploitability is defined for two-player zero-sum games, but "
                         f"{policy._tree.name} has {policy.spec.num_seats} seats. Use "
                         "nash_conv(policy), the sum of the seats' gains")
    return _halve(nash_conv(policy))


@dataclass(frozen=True)
class _Tree:
    spec: GameSpec
    name: str  # the game as texts write it
    handle: object
    keys: tuple[bytes, ...]
    rows: dict
    legal: np.ndarray
    nodes: int


@cache
def _built(game_id, options):
    """Each tree once."""
    spec = read(_native.describe(game_id, dict(options)))
    default = _native.games()[game_id]
    shown = ", ".join(f'"{name}": {value!r}' for name, value in options if default[name] != value)
    name = f"{game_id} with {{{shown}}}" if shown else game_id
    handle, keys, legal, nodes = _native.tree(game_id, dict(options), name)
    legal = np.frombuffer(legal, np.bool_).reshape(len(keys), spec.action_spec.num_actions)
    return _Tree(spec, name, handle, tuple(keys), {key: i for i, key in enumerate(keys)}, legal, nodes)


def _tree(spec):
    """The tree of the spec's game, refused if this version of cardshark plays it otherwise."""
    tree = _built(spec.game_id, tuple(spec.variant.items()))
    if spec != tree.spec:
        raise ValueError(f"the spec is for another version of {spec.game_id}: its deck is "
                         f"{_deck(spec)}, but this version of cardshark plays {_deck(tree.spec)}. "
                         "Use the version of cardshark that made the policy, or solve again")
    return tree


def _rows(probs, tree, order, names):
    """`probs` checked in the order given, then in key order, read-only."""
    if probs.dtype.kind not in "iuf":
        raise ValueError(f"probs have the type {probs.dtype.str}, but must be numbers")
    if probs.shape != tree.legal.shape:
        raise ValueError(f"probs has shape {probs.shape}, but must have shape {tree.legal.shape}: "
                         "one row for each key and one column for each action")
    probs, legal = probs.astype(np.float64), tree.legal[order]
    for j, a in np.argwhere(~((probs >= 0) & (probs <= 1)))[:1]:
        raise ValueError(f"probs[{j}, {a}] is {float(probs[j, a])!r}, but must be a number from 0 "
                         "to 1")
    for j, a in np.argwhere((probs != 0) & ~legal)[:1]:
        raise ValueError(f"probs[{j}, {a}] is {float(probs[j, a])!r}, but must be 0: {names[a]} is "
                         f"not legal there (key {tree.keys[order[j]].hex()})")
    sums = probs.sum(axis=1)
    for j in np.flatnonzero(np.abs(sums - 1) > 1e-9)[:1]:
        raise ValueError(f"probs[{j}] adds up to {float(sums[j])!r}, but must add up to 1 within "
                         f"1e-9 (key {tree.keys[order[j]].hex()})")
    rows = np.empty_like(probs)
    rows[order] = probs
    rows.flags.writeable = False
    return rows


def _spec(game_id, variant):
    if not isinstance(variant, Mapping | None):
        raise ValueError(f"variant is {variant!r}, but must be a mapping such as "
                         '{"players": 3, "ranks": 4}')
    return read(_native.describe(str(game_id), dict(variant or {})))


def _algorithm(name):
    shown, names = f'"{name}"' if isinstance(name, str) else repr(name), [f'"{n}"' for n in RUNNING]
    if isinstance(name, str) and name in RUNNING:
        return name
    if isinstance(name, str) and name in KNOWN:
        raise ValueError(f"algorithm is {shown}, which is planned but not available yet. Use "
                         f"{_or(names)}")
    must = "one of " + ", ".join(names) if len(names) > 2 else _or(names)
    raise ValueError(f"algorithm is {shown}, but must be {must}")


def _iterations(iterations):
    number = whole(iterations)
    if number is None or number < 1:
        raise ValueError(f"iterations is {iterations!r}, but must be a whole number of at least 1")
    return checked("iterations", number, 1, 2**64 - 1)


def _check(policy):
    if not isinstance(policy, TabularPolicy):
        kind = type(policy).__name__
        raise ValueError(f"policy is {'an' if kind[0] in 'aeiou' else 'a'} {kind}, but must be a "
                         "TabularPolicy. A mapping of keys to probabilities becomes one with "
                         "TabularPolicy(spec, keys, probs)")


def _evaluate(policy, what, seat=0):
    figures = _native.evaluate(policy._tree.handle, policy.probs, what, seat)
    return [Evaluation(*figure, policy.algorithm, policy.iterations) for figure in figures]


def _halve(conv):  # As OpenSpiel defines it: exploitability is NashConv / 2.
    return replace(conv, value=conv.value / 2, measure="exploitability")


def _two_zero_sum(spec):
    return spec.num_seats == 2 and spec.payoff == "zero-sum"


def _or(items):
    items = [str(item) for item in items]
    return ", ".join(items[:-1]) + " or " + items[-1]


def _deck(spec):
    return f'("{spec.deck[0]}", {spec.deck[1]})'
