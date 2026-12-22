"""The loop of a training run: play, learn, look, stop."""

import platform
import time
from collections.abc import Mapping
from dataclasses import dataclass

import numpy as np

from cardshark import _native
from cardshark.agents.policy import Agent
from cardshark.env.make import make_vec
from cardshark.env.whole import checked, whole
from cardshark.solver import Evaluation, TabularPolicy, exploitability
from cardshark.train.collect import Collector
from cardshark.train.learner import TrainingContext

# How each figure that a stopping rule can ask for is made.
FIGURES = {"exploitability": lambda spec, policy: exploitability(TabularPolicy.from_policy(spec, policy))}


@dataclass(frozen=True, eq=False)
class Look:
    """One measurement of the policy, before training and then every `updates_per_look` updates; only
    here is the stopping rule judged.

    number   0 before training, then 1, 2, 3 and so on.
    updates  How many updates so far.
    steps    How many steps so far. One step is one decision at one table.
    seconds  Time worked so far. The time a computer sleeps may count.
    figures  What the stopping rule needs, such as `look.figures["exploitability"]`.
    metrics  What the last `update()` returned, as floats; empty at look 0.
    games    None: exact figures deal no games.

    Two looks are equal if all but `seconds` is equal. NaN equals NaN.
    """

    number: int
    updates: int
    steps: int
    seconds: float
    figures: Mapping[str, Evaluation]
    metrics: Mapping[str, float]
    games: None = None

    def __eq__(self, other):
        if not isinstance(other, Look):
            return NotImplemented
        names = ("number", "updates", "steps", "figures", "games")
        return (all(getattr(self, name) == getattr(other, name) for name in names)
                and self.metrics.keys() == other.metrics.keys()
                and all(np.array_equal(value, other.metrics[name], equal_nan=True) for name, value in self.metrics.items()))

    __hash__ = None

    def __str__(self):
        return ", ".join([f"look {self.number}: {self.steps:,} steps", f"{self.seconds:,.1f} s", *map(str, self.figures.values())])


@dataclass(frozen=True, eq=False)
class TrainingResult:
    """What a run gave.

    policy      The policy of the last look, not the best of the run.
    stopped_by  Every simple stopping rule that was met at the last look.
    looks       All looks, the one before training first.
    seed        The seed in use, also if the system chose it.
    """

    policy: Agent
    stopped_by: tuple
    looks: tuple[Look, ...]
    seed: int


class Trainer:
    """Trains a learner by letting its policy play in every seat, until a stopping rule is met.

    learner           Your training method, see `Learner`.
    game_id, variant  The game, as in `make`.
    stop              The stopping rule. It is judged at looks only: before training, and then after
                      every `updates_per_look` updates. So a run passes a limit by up to one look.
    num_envs          How many tables play side by side.
    steps_per_env     How many steps each table plays before each update.
    updates_per_look  How many updates lie between two looks. For Kuhn, start with 256 tables, 16
                      steps and 25 updates.
    seed              One number, as in `make`. The same seed and settings give the same run, if your
                      learner repeats itself and no limit of time stops it.
    on_evaluate       Called with each `Look`; `on_evaluate=print` shows progress.

    A Trainer runs once, also if the run is interrupted, for example by Ctrl-C. `looks` then still holds
    the looks so far, and your learner stays as it was at that moment, perhaps in the middle of an
    update. Take `learner.policy()` before you give the learner to a new Trainer: that calls `on_start`,
    where most learners begin afresh. With the same settings, a fresh learner and `seed=trainer.seed`, a
    new Trainer repeats the run from the start, under the conditions named at `seed`; it does not go on
    with it.
    """

    def __init__(self, learner, game_id, variant=None, *, stop, num_envs, steps_per_env, updates_per_look, seed=None,
                 on_evaluate=None, opponents=None):
        if opponents is not None:
            raise ValueError("opponents is planned but not available yet: the policy plays in every seat. Leave it out")
        if isinstance(stop, type) or not callable(getattr(stop, "met", None)):
            raise ValueError(f"stop is {stop!r}, but must be a stopping rule, such as ExploitabilityAtMost(0.05) or "
                             "StepLimit(1_000_000)")
        steps_per_env = _at_least_1("steps_per_env", steps_per_env)
        self._updates_per_look = _at_least_1("updates_per_look", updates_per_look)
        seed = None if seed is None else checked("seed", seed, 0, 2**64 - 1)  # one number, not one for each table
        env = make_vec(game_id, num_envs, variant, seed)
        stop.check(env.spec)
        steps, seconds = stop.limits()
        self._steps_per_update = env.num_envs * steps_per_env
        if steps is not None:  # the look at which the limit is met
            look = self._steps_per_update * self._updates_per_look
            steps = -(-steps // look) * look
        self._context = TrainingContext(env.spec, env.num_envs, steps_per_env, steps, seconds)
        self._collector = Collector(learner, env, steps_per_env)
        self._stop, self._on_evaluate = stop, on_evaluate
        self._looks, self._ran = (), False
        # Where the run began or went on, under which rule and with which versions.
        self._segments = [{"first_look": 0, "stop": stop.to_dict(), "stopped_by": [], "cardshark": _native.__version__,
                           "numpy": np.__version__, "processor": platform.processor() or platform.machine()}]

    @property
    def looks(self) -> tuple[Look, ...]:
        """All looks so far, also during a run and after an interrupted one."""
        return self._looks

    @property
    def seed(self) -> int:
        """The seed in use, also if the system chose it."""
        return self._collector.env.seed

    def run(self) -> TrainingResult:
        """Train until the stopping rule is met."""
        if self._ran:
            raise RuntimeError("a Trainer runs once. To go on from its last checkpoint, use Trainer.resume(...)")
        self._ran, self._began, metrics = True, time.perf_counter(), {}
        self._collector.start(self._context)
        while not (met := self._look(metrics)):
            for _ in range(self._updates_per_look):
                metrics = self._collector.update()
        return TrainingResult(self._collector.agent, met, self._looks, self.seed)

    def _look(self, metrics) -> tuple:
        """Measure, read the clock once, judge, then tell the user. Gives the rules that are met."""
        number, updates, policy = len(self._looks), self._collector.updates, self._collector.agent
        figures = {name: FIGURES[name](self._context.spec, policy) for name in self._stop.needs(number)}
        seconds = time.perf_counter() - self._began
        look = Look(number, updates, updates * self._steps_per_update, seconds, figures, metrics)
        looks = (*self._looks, look)
        met = self._stop.met(looks)
        self._looks = looks
        self._segments[-1]["stopped_by"] = [rule.to_dict() for rule in met]
        if self._on_evaluate:
            self._on_evaluate(look)
        return met


def _at_least_1(name, value) -> int:
    number = whole(value)
    if number is None or number < 1:
        raise ValueError(f"{name} is {value!r}, but must be a whole number of at least 1")
    return number
