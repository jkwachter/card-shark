"""Playing with the learner's policy in every seat, one batch and one update at a time."""

from collections.abc import Mapping
from hashlib import sha256

import numpy as np

from cardshark.agents.policy import refuse_memory
from cardshark.train.learner import Batch

NEEDED = ("observe", "update", "policy", "state_dict", "load_state_dict")
BEFORE = ("observation", "action_mask", "current_player")  # what a decision starts from
AFTER = ("rewards", "terminated", "truncated")  # what follows from it


def agent_rng(seed, update, step) -> np.random.Generator:
    """The chance of an agent in one call of `act`. It never changes, because it decides which games
    are played. The hash keeps the seed, which gives away every hand, out of the agent's sight; it
    does not stop somebody who tries out seeds."""
    digest = sha256(f"cardshark agent {seed} {update} {step}".encode()).digest()
    return np.random.default_rng(int.from_bytes(digest[:16], "little"))


class Collector:
    """Lets a learner play at the tables of a `VecEnv` and learn from it. Used by the Trainer.

    Each table plays a deal of its own, so one call of `act` never holds two seats of one deal.
    """

    def __init__(self, learner, env, steps_per_env):
        kind = type(learner).__name__
        for name in NEEDED:
            if not callable(getattr(learner, name, None)):
                raise ValueError(f"{kind} has no method {name}, which a learner needs. It needs "
                                 f"{', '.join(NEEDED[:-1])} and {NEEDED[-1]}")
        if fields := getattr(learner, "batch_fields", None):
            fields = [fields] if isinstance(fields, str) else fields
            asked = ", ".join(f'"{field}"' for field in fields)
            raise ValueError(f"{kind} asks for the batch_fields {asked}, which are planned but not available yet. "
                             "Leave it out")
        self.learner, self.env, self.steps_per_env = learner, env, steps_per_env
        self.updates = 0

    def start(self, context, state=None, updates=0, now=None):
        """Everything up to the first game. A resumed run hands over what it goes on from."""
        if hasattr(self.learner, "on_start"):
            self.learner.on_start(context)
        if state is not None:
            self.learner.load_state_dict(state)
        self.updates = updates
        self.ask_policy()
        self.now = self.env.reset() if now is None else now

    def update(self) -> dict[str, float]:
        """Play one batch and learn from it. Returns what the learner says about it."""
        self.learner.observe(self._batch())
        metrics = _numbers(self.learner.update())
        self.updates += 1
        self.ask_policy()
        return metrics

    def ask_policy(self):
        """The learner's policy as it is now plays from here on."""
        agent = self.learner.policy()
        if not callable(getattr(agent, "act", None)):
            raise ValueError(f"policy() returned {a_or_an(agent)}, which has no method act. Return a cardshark.Policy or "
                             "another agent")
        refuse_memory(agent)
        self.agent = agent

    def _act(self, step):
        """The actions of the agent for the present step, which is `step` of this batch."""
        chance = {"rng": agent_rng(self.env.seed, self.updates, step)} if getattr(self.agent, "requires_rng", False) else {}
        answer = self.agent.act(self.now.observation, self.now.action_mask, **chance)
        if not isinstance(answer, tuple) or len(answer) != 2:
            raise ValueError(f"act returned {a_or_an(answer)}, but must return two things: the actions and None")
        if answer[1] is not None:
            raise ValueError("act returned a state, but agents with memory are planned and not available yet. Return "
                             "the actions and None")
        return np.array(answer[0])

    def _batch(self) -> Batch:
        steps, tables, finals = self.steps_per_env, self.env.num_envs, []
        like = {name: getattr(self.now, name) for name in BEFORE + AFTER}
        columns = {name: np.empty((steps, *array.shape), array.dtype) for name, array in like.items()}
        action = np.empty((steps, tables), np.int64)
        for t in range(steps):
            # Copied before `act`, so that an agent that writes to its arrays changes nothing here.
            for name in BEFORE:
                columns[name][t] = getattr(self.now, name)
            chosen = self._act(t)
            self.now = self.env.step(chosen)  # refuses what is no legal action
            action[t] = chosen
            for name in AFTER:
                columns[name][t] = getattr(self.now, name)
            finals.append(self.now.final_observation[self.now.terminated | self.now.truncated])
        returns, finished = _returns(columns["rewards"], columns["terminated"] | columns["truncated"],
                                     columns["current_player"])
        return Batch(**columns, action=action, returns=returns, finished=finished,
                     final_observation_all_seats=np.concatenate(finals), policy_id=np.zeros_like(action),
                     policy_version=np.full_like(action, self.updates), env_id=self.now.env_id.copy())


def _returns(rewards, over, seat):
    """For each decision, what its seat wins up to the end of the game, and whether that end is there."""
    returns, finished = np.empty(over.shape, np.float32), np.empty(over.shape, bool)
    rows, won, ended = np.arange(over.shape[1]), np.zeros(rewards.shape[1:]), np.zeros(over.shape[1], bool)
    for t in reversed(range(len(over))):
        won = rewards[t] + np.where(over[t][:, None], 0, won)
        ended |= over[t]
        returns[t], finished[t] = np.where(ended, won[rows, seat[t]], np.nan), ended
    return returns, finished


def _numbers(metrics) -> dict[str, float]:
    if not isinstance(metrics, Mapping):
        raise ValueError(f"update returned {a_or_an(metrics)}, but must return a dict of numbers; {{}} is allowed")
    numbers = {}
    for name, value in metrics.items():
        try:
            number = None if isinstance(value, (str, bytes)) else float(value)
        except (TypeError, ValueError):
            number = None
        if number is None:
            raise ValueError(f'update()["{name}"] is {value!r}, but must be a number')
        numbers[name] = number
    return numbers


def a_or_an(value) -> str:
    """What a value is, in words: "an array"."""
    kind = "array" if isinstance(value, np.ndarray) else type(value).__name__
    return "None" if value is None else f"{'an' if kind[0] in 'aeiouAEIOU' else 'a'} {kind}"
