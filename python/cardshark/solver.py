"""Exact solving of small games: tabular solvers, best response, NashConv and exploitability."""

import secrets
from collections.abc import Mapping
from dataclasses import dataclass, field, replace
from functools import cache, partial
from numbers import Real

import numpy as np

from cardshark import _native
from cardshark.agents.policy import Policy, check_probabilities, refuse_memory, shown, sum_tolerance
from cardshark.env.spec import GameSpec, read
from cardshark.env.whole import checked, whole

ALGORITHMS = _native.algorithms()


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
        made = "" if self.algorithm is None else f", of the average policy of {self.algorithm}"
        made += "" if self.algorithm is None or self.iterations is None else f" after {self.iterations} iterations"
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
    seed            The seed in use, also if the system chose it; None for algorithms without random numbers.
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


@dataclass(frozen=True)
class Situation:
    """Row i in words: who decides, the cards that seat sees, and the actions it has seen.

    Rely on its fields; its text may become clearer in a later version.

    seat     The seat that decides.
    own      Codes of the cards this seat sees that are not shown to every seat, such as ("K",) or ("Qh",).
    shown    Codes of the cards every seat sees, such as ("Ks",).
    actions  Every action this seat has seen, in order, as (seat, word): ((0, "check"), (1, "bet")).
    """

    seat: int
    own: tuple[str, ...]
    shown: tuple[str, ...]
    actions: tuple[tuple[int, str], ...]
    _text: str = field(default="", repr=False, compare=False)

    def __str__(self):
        return self._text


class TabularPolicy(Policy):
    """A probability for every action at every information state of a game, with the key of each row.
    It is a `Policy`, so it can play.

    An information state is everything a seat has seen when it decides; `step.info_state_key` names
    it. Row i belongs to `keys[i]`. Row numbers may change between versions of cardshark; keys do
    not. So store and look up by key, never by row number. The arrays are read-only.

    spec    A GameSpec, from `env.spec` or `policy.spec`.
    keys    Every information state of the game where a seat decides, each once, in any order. Keep
            them as bytes in a list or tuple: a NumPy array of bytes drops their trailing zero bytes,
            and the keys then no longer match.
    probs   Shape (I, A): row j belongs to the key given at place j. Rows of float32 may miss 1 by a
            little (about 6e-5 with five actions, at most 1e-4) and are then divided by their sum;
            other rows must add up to 1 within 1e-9.
    algorithm, iterations, seed    How the policy was made, if a solver made it.

    It checks everything once, copies the arrays, sorts the keys and moves the rows of `probs` with
    them. Rows are kept as given, not normalised. To change a policy: copy `probs`, change the copy,
    and make a new policy. A pickled policy is checked again when it is loaded. Policies are equal
    only to themselves: compare their arrays with `np.array_equal`.
    """

    def __init__(self, spec, keys, probs, *, algorithm=None, iterations=None, seed=None):
        tree, order, seen = _tree(spec), [], {}
        for j, key in enumerate(keys):
            if not isinstance(key, bytes):
                raise ValueError(f"keys[{j}] is {key!r}, but must be bytes, such as step.info_state_key")
            if key not in tree.rows:
                raise ValueError(f"keys[{j}] is no information state of {tree.name} where a seat decides. Keys "
                                 "come from step.info_state_key, or from a policy of the same game")
            if key in seen:
                raise ValueError(f"keys[{j}] repeats keys[{seen[key]}], but each key may appear only once")
            seen[key] = j
            order.append(tree.rows[key])
        if len(order) < len(tree.keys):
            missing = [key for key in tree.keys if key not in seen]
            more = f", and {len(missing) - 1} more" if len(missing) > 1 else ""
            raise ValueError(f"the policy has {len(order)} keys, but {tree.name} has {len(tree.keys)} "
                             f"information states. Missing: {_words(tree, tree.rows[missing[0]])}{more}")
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

    @classmethod
    def from_mapping(cls, spec, rows) -> "TabularPolicy":
        """A policy from a mapping of each key to its probabilities. Same checks as the constructor."""
        if not isinstance(rows, Mapping):
            raise TypeError(f"rows must be a mapping of each key to its probabilities, not {type(rows).__name__}")
        if isinstance(spec, GameSpec):
            tree, width = _tree(spec), spec.action_spec.num_actions
            for key, row in rows.items():
                if isinstance(key, bytes) and key in tree.rows and len(row) != width:
                    raise ValueError(f"the row for ({_words(tree, tree.rows[key])}) has {len(row)} numbers, but "
                                     f"must have {width}, one for each action")
        return cls(spec, list(rows), list(rows.values()))

    @classmethod
    def from_policy(cls, spec, policy) -> "TabularPolicy":
        """Any `Policy` as a table: its probabilities at every information state, asked in one call.

        Each answer may depend on its own row only. To test that, it asks twice more, with half of
        the rows changed and the others in their places, and refuses a row that moves by more than
        1e-6. Then it asks the last row alone, within 1e-3, because float32 rounds differently there.
        This finds accidents, such as a layer that normalises over the batch; it proves nothing. A
        policy that answers differently for another number of rows does not play as measured.
        """
        tree, kind = _tree(spec), type(policy).__name__
        if not isinstance(policy, Policy):
            raise ValueError(f"{kind} is not a cardshark.Policy, which exploitability needs. Derive it from Policy "
                             "and write probabilities")
        refuse_memory(policy)
        _refuse_own_act(policy)
        observation = _situations(spec.game_id, tuple(spec.variant.items()))[1]

        def ask(rows):  # Copies in and out: the policy may write to its arrays, or answer in the same one each time.
            probs = np.array(policy.probabilities(observation[rows], tree.legal[rows]))
            check_probabilities(probs, tree.legal[rows], spec.action_spec.names)
            return probs

        every = np.arange(len(tree.keys))
        probs, even = ask(every), every % 2 == 0
        # Copies of one row, because the other rows in another order would leave their mean as it was. Then one row, as
        # a lobby asks: there an honest network of float32 may move by up to 1e-4.
        for rows, kept, limit in ((np.where(even, every, 0), even, 1e-6), (np.where(even, 1, every), ~even, 1e-6),
                                  (every[-1:], slice(None), 1e-3)):
            moved = (np.abs(ask(rows) - probs[rows]) > limit).any(axis=1)
            for i in rows[kept][moved[kept]][:1]:
                raise ValueError(f"probabilities of row {i} changed when other rows changed. Each answer may depend on "
                                 "its own row only, not on other rows or on chance. A network must be in evaluation "
                                 "mode")
        return cls(spec, tree.keys, probs)

    def probabilities(self, observation, action_mask):
        """The row of each observation, which must be as the environment gave it."""
        rows = _by_observation(self.spec.game_id, tuple(self.spec.variant.items()))
        found = [rows.get(row.tobytes()) for row in np.asarray(observation, np.float32)]
        if None in found:
            raise ValueError(f"observation[{found.index(None)}] belongs to no information state of {self._tree.name}. "
                             "Pass it as the environment gave it: float32, not scaled")
        return self.probs[found]

    def situation(self, i) -> Situation:
        """Row i in words: who decides, the cards that seat sees, and the actions it has seen."""
        number = whole(i)
        if number is None or not 0 <= number < len(self.keys):
            raise IndexError(f"i is {i!r}, but must be from 0 to {len(self.keys) - 1}")
        return _situations(self.spec.game_id, tuple(self.spec.variant.items()))[0][number]

    def row(self, key) -> int:
        """The row number of a key, such as `step.info_state_key`.

        The key must come from a table of the policy's own game: keys of different games can be equal.
        """
        if key is None:
            raise ValueError("key is None, which a step has after the end of a game. Check terminated first")
        if not isinstance(key, bytes) or key not in self._tree.rows:
            raise KeyError(f"no row for this key: it is no information state of {self._tree.name} where a "
                           f"seat decides. Use a key from a table of {self._tree.name}")
        return self._tree.rows[key]

    def __len__(self):
        return len(self.keys)

    def __reduce__(self):
        made = {"algorithm": self.algorithm, "iterations": self.iterations, "seed": self.seed}
        return partial(TabularPolicy, **made), (self.spec, self.keys, self.probs)


def solve(game_id, algorithm, *, iterations, variant=None, target=None, seed=None) -> Solution:
    """Compute an approximate equilibrium of a game such as "leduc" with a tabular solver, and return
    its average policy.

    The algorithm has no default, so the same call gives the same policy in every later version; for
    "es-mccfr" that takes a `seed`. The average policy, not the last iterate, is what converges. With
    three seats the solver runs, but nothing guarantees that it approaches an equilibrium: read
    `nash_conv` of the result. Other Python threads run during a solve; Ctrl-C stops it within about
    0.1 s and keeps nothing.

    algorithm   "cfr+", "dcfr", "pcfr+", "hs-dcfr-30" or "es-mccfr". Each name fixes the method and its
                parameters for good.
                "hs-dcfr-30" (Zhang, McAleer and Sandholm, arXiv:2404.09097v2) spreads its
                schedule over `iterations`, so it takes no `target`. Its average weights iteration t by
                t^gamma, which reproduces the paper's figures, not by the step-by-step discount that
                the paper prints (Eq. 3). The paper's proof of convergence covers only the latter.
                "es-mccfr" samples cards and the other seat's actions instead of walking the whole game:
                cheaper, less exact iterations. Two seats only.
    iterations  How many iterations at most, at least 1.
    variant     As in `make`.
    target      None, or stop at the first check whose exploitability is at most `target`, in chips
                per game. Checked after every 100th iteration, for "es-mccfr" after every 10,000th, and
                after the last. Checking draws no random numbers and changes no iterate. Two-player
                zero-sum games only. See `exploitability`.
    seed        Only for "es-mccfr". The same seed, `iterations` and `target` give the same policy bit
                for bit, on Windows and Linux. Without a seed the system chooses, and `Solution.seed`
                says what it chose.
    """
    spec = _spec(game_id, variant)
    tree, algorithm, iterations = _tree(spec), _algorithm(algorithm), _iterations(iterations)
    if algorithm == "es-mccfr" and spec.num_seats != 2:
        others = _or(f'"{name}"' for name in ALGORITHMS if name != algorithm)
        raise ValueError(f"es-mccfr runs with two seats only, but {tree.name} has {spec.num_seats}. Use {others}")
    if target is not None:
        if isinstance(target, bool) or not isinstance(target, Real) or not target > 0:
            raise ValueError(f"target is {target!r}, but must be a number above 0, in chips per game")
        if not _two_zero_sum(spec):
            raise ValueError(f"target is an exploitability, which only two-player zero-sum games have, but "
                             f"{tree.name} {_unfit(spec)}. Give iterations alone, then read "
                             "nash_conv of the result")
        if algorithm == "hs-dcfr-30":
            raise ValueError(f"target is {target!r}, but hs-dcfr-30 fixes its schedule by iterations and must run "
                             "all of them. Leave target out")
        target = float(target)
    if seed is not None:
        seed = checked("seed", seed, 0, 2**64 - 1)
        if algorithm != "es-mccfr":
            raise ValueError(f"seed is {seed}, but {algorithm} uses no random numbers, so it would change "
                             "nothing. Leave seed out")
    elif algorithm == "es-mccfr":
        seed = secrets.randbits(64)
    probs, done = _native.solve(tree.handle, algorithm, iterations, target, seed)
    probs = np.frombuffer(probs, np.float64).reshape(tree.legal.shape)
    policy = TabularPolicy(spec, tree.keys, probs, algorithm=algorithm, iterations=done, seed=seed)
    conv = nash_conv(policy)
    return Solution(policy, algorithm, done, seed, tuple(_evaluate(policy, "values")), conv,
                    _halve(conv) if _two_zero_sum(spec) else None)


def best_response(policy, seat) -> BestResponse:
    """What one seat can win at most against a policy that every other seat follows.

    Exact: the whole game tree is evaluated. Among actions of equal value it takes the lowest number.
    The tree of each spec is built once and shared.
    """
    _check(policy)
    seats, number = policy.spec.num_seats, whole(seat)
    if number is None or not 0 <= number < seats:
        raise ValueError(f"seat is {seat!r}, but must be {_or(range(seats))}: {policy._tree.name} has {seats} "
                         "seats")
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
        raise ValueError(f"exploitability is defined for two-player zero-sum games, but {policy._tree.name} "
                         f"{_unfit(policy.spec)}. Use nash_conv(policy), the sum of the seats' gains")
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
    if not isinstance(spec, GameSpec):
        raise ValueError(f"spec is {spec!r}, but must be a GameSpec, such as env.spec or policy.spec")
    tree = _built(spec.game_id, tuple(spec.variant.items()))
    if spec != tree.spec:
        if spec.to_dict() == tree.spec.to_dict():  # such as an observation_spec that is a dict
            raise ValueError("spec holds the right data in the wrong types. Use env.spec or policy.spec")
        name, old, new = _difference(spec.to_dict(), tree.spec.to_dict())
        raise ValueError(f"the spec is for another version of {spec.game_id}: its {name} is {_shown(old)}, but "
                         f"this version of cardshark has {_shown(new)}. Use the version of cardshark that made "
                         "the policy, or solve again")
    return tree


def _difference(old, new):
    """The first field that differs, as "action_spec.version", and its two values."""
    name = next(name for name in old if old[name] != new[name])
    if isinstance(old[name], dict):
        inner, *values = _difference(old[name], new[name])
        return f"{name}.{inner}", *values
    return name, old[name], new[name]


def _shown(value):
    if isinstance(value, tuple):
        return "(" + ", ".join(map(_shown, value)) + ")"
    return f'"{value}"' if isinstance(value, str) else repr(value)


@cache
def _situations(game_id, options):
    """Every information state in words, and what its seat observes there, both in key order."""
    situations, rows = _native.situations(game_id, dict(options))
    found, shape = [], _built(game_id, options).spec.observation_spec.shape
    for seat, own, shown, happened in situations:
        steps = [f"{word} shown" if by is None else f"seat {by} {word}" for by, word in happened]
        text = f"so far: {', '.join(steps)}" if steps else "nothing has happened yet"
        found.append(Situation(seat, tuple(own), tuple(shown), tuple(step for step in happened if step[0] is not None),
                               f"seat {seat} holds {', '.join(own)}; {text}"))
    return tuple(found), np.frombuffer(rows, np.float32).reshape(-1, *shape)


@cache
def _by_observation(game_id, options):
    """The row number of each observation."""
    seen = _situations(game_id, options)[1]
    rows = {row.tobytes(): i for i, row in enumerate(seen)}
    if len(rows) < len(seen):
        raise ValueError(f"two information states of {_built(game_id, options).name} have the same observation, so "
                         "this table cannot be looked up by observation. Use row(key)")
    return rows


def _words(tree, i):
    return str(_situations(tree.spec.game_id, tuple(tree.spec.variant.items()))[0][i])


def _rows(probs, tree, order, names):
    """`probs` checked in the order given, then in key order, read-only."""
    if probs.dtype.kind not in "iuf":
        raise ValueError(f"probs have the type {probs.dtype.str}, but must be numbers")
    if probs.shape != tree.legal.shape:
        raise ValueError(f"probs has shape {probs.shape}, but must have shape {tree.legal.shape}: "
                         "one row for each key and one column for each action")
    within = sum_tolerance(probs)
    probs, legal = probs.astype(np.float64), tree.legal[order]
    for j, a in np.argwhere(~((probs >= 0) & (probs <= 1)))[:1]:
        raise ValueError(f"probs[{j}, {a}] is {float(probs[j, a])!r}, but must be a number from 0 to 1")
    for j, a in np.argwhere((probs != 0) & ~legal)[:1]:
        raise ValueError(f"probs[{j}, {a}] is {float(probs[j, a])!r}, but must be 0: {names[a]} is not legal "
                         f"there ({_words(tree, order[j])})")
    sums = probs.sum(axis=1)
    for j in np.flatnonzero(np.abs(sums - 1) > within)[:1]:
        raise ValueError(f"probs[{j}] adds up to {float(sums[j])!r}, but must add up to 1 within "
                         f"{shown(within)} ({_words(tree, order[j])})")
    rows = np.empty_like(probs)
    rows[order] = probs if within == 1e-9 else probs / sums[:, None]
    rows.flags.writeable = False
    return rows


def _spec(game_id, variant):
    if not isinstance(variant, Mapping | None):
        raise ValueError(f'variant is {variant!r}, but must be a mapping such as {{"players": 3, "ranks": 4}}')
    return read(_native.describe(str(game_id), dict(variant or {})))


def _algorithm(name):
    shown, names = f'"{name}"' if isinstance(name, str) else repr(name), [f'"{n}"' for n in ALGORITHMS]
    if isinstance(name, str) and name in ALGORITHMS:
        return name
    raise ValueError(f"algorithm is {shown}, but must be one of {', '.join(names)}")


def _iterations(iterations):
    number = whole(iterations)
    if number is None or number < 1:
        raise ValueError(f"iterations is {iterations!r}, but must be a whole number of at least 1")
    return checked("iterations", number, 1, 2**64 - 1)


def _refuse_own_act(policy):
    if policy.act != Policy.act.__get__(policy):  # in its class, set on the object, or lent from another policy
        raise ValueError(f"{type(policy).__name__} has an act of its own, so it may play differently from its "
                         "probabilities, which is what exploitability measures. Remove act, or use StepLimit or TimeLimit")


def _check(policy):
    """Refuse what is no table, and a table that does not play the rows it stores."""
    kind = type(policy).__name__
    if isinstance(policy, TabularPolicy):
        _refuse_own_act(policy)
        if policy.probabilities != TabularPolicy.probabilities.__get__(policy):
            raise ValueError(f"{kind} has probabilities of its own, so it does not play the rows it stores. Make a table "
                             "of what it plays with TabularPolicy.from_policy(spec, policy)")
    else:
        way = ("Make one with TabularPolicy.from_policy(spec, policy)" if isinstance(policy, Policy) else
               "A mapping of keys to probabilities becomes one with TabularPolicy.from_mapping(spec, rows)")
        raise ValueError(f"policy is {'an' if kind[0] in 'aeiou' else 'a'} {kind}, but must be a TabularPolicy. {way}")


def _evaluate(policy, what, seat=0):
    figures = _native.evaluate(policy._tree.handle, policy.probs, what, seat)
    return [Evaluation(*figure, policy.algorithm, policy.iterations) for figure in figures]


def _halve(conv):  # As OpenSpiel defines it: exploitability is NashConv / 2.
    return replace(conv, value=conv.value / 2, measure="exploitability")


def _two_zero_sum(spec):
    return spec.num_seats == 2 and spec.payoff == "zero-sum"


def _unfit(spec):
    """Why a game that is not `_two_zero_sum` has no exploitability."""
    return "is not zero-sum" if spec.num_seats == 2 else f"has {spec.num_seats} seats"


def _or(items):
    items = [str(item) for item in items]
    return ", ".join(items[:-1]) + " or " + items[-1]

