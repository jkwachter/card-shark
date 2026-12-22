"""The loop of a training run: play, learn, look, stop."""

import platform
import time
import warnings
from collections.abc import Mapping
from dataclasses import asdict, dataclass

import numpy as np

from cardshark import _native
from cardshark.agents.policy import Agent
from cardshark.env.make import make_vec
from cardshark.env.whole import checked, whole
from cardshark.solver import Evaluation, TabularPolicy, exploitability
from cardshark.train.checkpoint import Folder, difference, fingerprint, pack, pack_state, processor, unpack
from cardshark.train.collect import Collector
from cardshark.train.learner import TrainingContext
from cardshark.train.rules import checked_rule, rule_from_dict

# How each figure that a stopping rule can ask for is made.
FIGURES = {"exploitability": lambda spec, policy: exploitability(TabularPolicy.from_policy(spec, policy))}

# What a checkpoint holds, beside the learner's state and the unfinished games.
RUN = "spec settings looks segments tables"
SETTINGS = "game_id variant num_envs steps_per_env updates_per_look seed"
SEGMENT = "first_look stop stopped_by cardshark numpy system processor learner"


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
    stopped_by  The simple stopping rules that were met at the last look. Those joined by `&` are named
                only if all of them were met.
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
    seed              One number, as in `make`. The same seed and settings give the same run on the same
                      machine and operating system, with the same NumPy and the same number of threads,
                      if your learner repeats itself and no limit of time stops it.
    checkpoint_dir    None, or a new or empty folder where the run saves itself at each look, for
                      `Trainer.resume`. Only the newest state is kept. With the seed in it, it gives
                      away every hand of the run: it is for training only.
    on_evaluate       Called with each `Look`; `on_evaluate=print` shows progress.

    A Trainer runs once, also if the run is interrupted, for example by Ctrl-C. `looks` then still holds
    the looks so far, and your learner stays as it was at that moment, perhaps in the middle of an
    update. Take `learner.policy()` before you give the learner to a new Trainer: that calls `on_start`,
    where most learners begin afresh. With the same settings, a fresh learner and `seed=trainer.seed`, a
    new Trainer repeats the run from the start, under the conditions named at `seed`. To go on with it
    instead, give a `checkpoint_dir` before you start, and use `Trainer.resume`.
    """

    def __init__(self, learner, game_id, variant=None, *, stop, num_envs, steps_per_env, updates_per_look, seed=None,
                 checkpoint_dir=None, on_evaluate=None, opponents=None):
        if opponents is not None:
            raise ValueError("opponents is planned but not available yet: the policy plays in every seat. Leave it out")
        checked_rule("stop", stop)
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
        # Where the run began or went on, under which rule and with what.
        self._segments = [{"first_look": 0, "stop": stop.to_dict(), "stopped_by": [], "cardshark": _native.__version__,
                           "numpy": np.__version__, "system": platform.system(), "processor": processor(),
                           "learner": type(learner).__qualname__}]
        self._folder = None if checkpoint_dir is None else Folder(checkpoint_dir)
        if self._folder:
            self._folder.claim()

    @classmethod
    def resume(cls, checkpoint_dir, learner, *, stop=None, on_evaluate=None) -> "Trainer":
        """Go on where a run was interrupted: `Trainer.resume("runs/kuhn", learner).run()`.

        Everything but the learner comes from the checkpoint.

        learner      A new learner with the same options, not the one of the interrupted run: that one
                     may still hold a batch. What `state_dict` does not hold, cardshark cannot check.
        stop         Another stopping rule, or None for the same one. If the last look already meets it,
                     `run` ends at once, and `result.policy` is what `learner.policy()` gives now. It
                     differs from the one measured if your callback changed the learner at that look.
        on_evaluate  Give the same one if it changes the learner. What it remembers itself is not saved.
                     It must change the learner given here, not the old one.

        A resumed run ends bit for bit like an uninterrupted one on the same machine and operating system,
        with the same NumPy and the same number of threads, if the learner's update is deterministic and
        no `TimeLimit` stops it. Deterministic means: all chance comes from generators in `state_dict`,
        and nothing depends on the order of a set. The work since the last look is done again.

        `run` replaces the checkpoint. Copy the folder before you try something.
        """
        folder = Folder(checkpoint_dir)
        run, looks, version, unfinished, saved = folder.read(_parse)
        trainer = cls(learner, on_evaluate=on_evaluate, **run["settings"],
                      stop=rule_from_dict(run["segments"][-1]["stop"]) if stop is None else stop)
        env, problem = trainer._collector.env, None
        try:
            same = env.spec.to_dict() == run["spec"]
            now = env._go_on(unfinished) if same else None
            same = same and fingerprint(env._tables.observe()) == run["tables"]
        except ValueError as error:
            same, problem = False, error
        if not same:
            raise ValueError(f"the unfinished games in {folder.shown} cannot be rebuilt: this version of cardshark plays "
                             f"{env.spec.game_id} differently. Use the version that wrote it: cardshark {version}"
                             ) from problem
        state = unpack(saved[0], [array.copy(order="K") for array in saved[1]])  # the learner may change them
        trainer._collector.start(trainer._context, state, looks[-1].updates, now)
        # Only now, because a `policy()` that changes the learner would make this another run.
        if place := difference(saved, pack_state(learner)):
            raise ValueError(f"after load_state_dict, {place} differs from the checkpoint. The learner must take back "
                             "everything it saved")
        trainer._folder, trainer._looks = folder, looks
        trainer._segments[0]["first_look"] = len(looks)
        _warn(run["segments"], trainer._segments[0])
        trainer._segments = run["segments"] + trainer._segments
        return trainer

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
            raise RuntimeError("a Trainer runs once" + (
                ", and this one saved nothing. Start a new one, with checkpoint_dir if you may want to go on later"
                if not self._folder else
                f". To go on from its last checkpoint, use Trainer.resume({self._folder.shown}, learner) with a new learner"
                if self._folder.holds_run() else
                ", and this one stopped before its first save. Start a new one; it may use the same checkpoint_dir"))
        if self._folder and not self._looks:  # another Trainer may have begun there since
            self._folder.claim()
        self._ran, self._began = True, time.perf_counter()
        if self._looks:  # resumed
            self._began -= self._looks[-1].seconds
            met = self._judge(self._looks)
            self._save()  # or a new rule would be forgotten if the run stopped again before the next look
        else:
            self._collector.start(self._context)
            met = self._look({})
        while not met:
            for _ in range(self._updates_per_look):
                metrics = self._collector.update()
                if self._folder and self._collector.updates == 1:
                    pack_state(self._collector.learner)  # many learners make part of their state only now
            met = self._look(metrics)
        return TrainingResult(self._collector.agent, met, self._looks, self.seed)

    def _look(self, metrics) -> tuple:
        """Measure, read the clock once, judge, tell the user, save. Gives the rules that are met."""
        number, updates, policy = len(self._looks), self._collector.updates, self._collector.agent
        figures = {name: FIGURES[name](self._context.spec, policy) for name in self._stop.needs(number)}
        seconds = time.perf_counter() - self._began
        look = Look(number, updates, updates * self._steps_per_update, seconds, figures, metrics)
        met = self._judge((*self._looks, look))
        if self._on_evaluate:
            self._on_evaluate(look)
        if self._folder:
            self._save()
        if self._on_evaluate and not met:  # it may have changed the learner, and a resumed run asks here too
            self._collector.ask_policy()
        return met

    def _judge(self, looks) -> tuple:
        met = self._stop.met(looks)
        self._looks = looks
        self._segments[-1]["stopped_by"] = [rule.to_dict() for rule in met]
        return met

    def _save(self):
        """Everything that `resume` needs. Whoever changes it gives the format another number."""
        env, (state, arrays) = self._collector.env, pack_state(self._collector.learner)
        spec = env.spec.to_dict()
        settings = {"game_id": spec["game_id"], "variant": spec["variant"], "num_envs": env.num_envs,
                    "steps_per_env": self._collector.steps_per_env, "updates_per_look": self._updates_per_look,
                    "seed": env.seed}
        run = {"spec": spec, "settings": settings, "looks": [asdict(look) for look in self._looks],
               "segments": self._segments, "tables": fingerprint(env._tables.observe())}
        self._folder.write({"run": pack(run, "run", arrays), "state": state, "unfinished": env._unfinished()}, arrays)


def _parse(content, arrays):
    """The parts of a checkpoint. Whatever is missing raises an error."""
    run = unpack(content["run"], arrays)
    for part, names in ((run, RUN), (run["settings"], SETTINGS), *((part, SEGMENT) for part in run["segments"])):
        if part.keys() != set(names.split()):
            raise KeyError
    looks = tuple(Look(**look | {"figures": {name: Evaluation(**figure) for name, figure in look["figures"].items()}})
                  for look in run["looks"])
    unpack(content["state"], arrays)  # is every array there?
    return run, looks, content["cardshark"], content["unfinished"], (content["state"], arrays)


def _warn(before, now):
    """Say what may make this run end otherwise: parts of it ran with something else."""
    for name, called in (("cardshark", "cardshark "), ("numpy", "NumPy "), ("system", ""),
                         ("processor", "the processor "), ("learner", "the learner ")):
        if others := [other for other in dict.fromkeys(part[name] for part in before) if other != now[name]]:
            text = f"parts of this run used {called}{' and '.join(others)} and it goes on with {now[name]}"
            text += (". If that is another method, start a new run" if name == "learner" else
                     ", so it may not end bit for bit like an uninterrupted one")
            warnings.warn(text, UserWarning, stacklevel=3)


def _at_least_1(name, value) -> int:
    number = whole(value)
    if number is None or number < 1:
        raise ValueError(f"{name} is {value!r}, but must be a whole number of at least 1")
    return number
