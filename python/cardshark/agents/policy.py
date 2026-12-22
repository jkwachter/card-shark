"""Agents, and policies that say with what probability they choose each action."""

from abc import ABC, abstractmethod
from typing import Protocol

import numpy as np


class Agent(Protocol):
    """Whatever chooses actions: a policy, a search, a program of yours.

    It sees only what the deciding seat knows. Keep nothing about a game in `self`: one agent may
    play at several tables.

    requires_rng  True if `act` wants the keyword argument `rng`, a `numpy.random.Generator`. It is
                  the only source of chance an agent may use. False if absent.
    stateful      True for an agent with memory, which is refused for now. False if absent.
    """

    def act(self, observation, action_mask, state=None):
        """Choose one legal action for each row, and return `(actions, None)`.

        observation  (N, ...) float32, as in `VecStep`: one row for each decision asked.
        action_mask  (N, A) True for each legal action.
        state        Always None for now, like the second thing returned.

        One call holds at most one row of a deal, and each answer may depend on its own row only.
        The arrays are the agent's own.
        """


class Policy(ABC):
    """An agent described by its probabilities: you write `probabilities`, and it supplies `act`.

    So the policy that is measured is the policy that plays.
    """

    requires_rng = True
    stateful = False

    @abstractmethod
    def probabilities(self, observation, action_mask):
        """The probability of each action in each row: shape (N, A), 0 where an action is not legal.

        Each row adds up to 1 within 1e-9; rows of float32 may miss it by a little more.
        """

    def act(self, observation, action_mask, state=None, *, rng):
        """Draw one action for each row. How it draws never changes, because it decides which games a
        seed gives: one `rng.random(N)`, then the first action whose running sum exceeds its number
        times the sum of the row."""
        rows = check_probabilities(self.probabilities(observation, action_mask), action_mask)
        sums = rows.cumsum(axis=1)
        return (sums > rng.random(len(sums))[:, None] * sums[:, -1:]).argmax(axis=1), None


class LinearPolicy(Policy):
    """A policy whose scores are `observation @ weights`, turned into probabilities over the legal
    actions by a softmax.

    weights  (numbers in an observation, A). They are copied; `policy.weights` is read-only.
    """

    def __init__(self, weights):
        self.weights = np.array(weights)
        if self.weights.ndim != 2 or self.weights.dtype.kind not in "iuf":
            raise ValueError(f"weights has shape {self.weights.shape} and type {self.weights.dtype}, but must be a "
                             "table of numbers: one row for each number of an observation, one column for each action")
        self.weights.flags.writeable = False

    def probabilities(self, observation, action_mask):
        scores = np.where(action_mask, observation.reshape(len(observation), -1) @ self.weights, -np.inf)
        powers = np.exp(scores - scores.max(axis=1, keepdims=True))
        return powers / powers.sum(axis=1, keepdims=True)


def refuse_memory(agent):
    if getattr(agent, "stateful", False):
        raise ValueError(f"{type(agent).__name__} says stateful = True, but agents with memory are planned and not "
                         "available yet. Leave it out and decide from the observation alone")


def sum_tolerance(probs) -> float:
    """How far a row of `probs` may miss 1."""
    return min(1e-4, 100 * float(np.finfo(np.float32).eps) * probs.shape[1]) if probs.dtype == np.float32 else 1e-9


def shown(tolerance) -> str:
    return f"{tolerance:.0e}".replace("e-0", "e-")


def check_probabilities(probs, legal, names=None) -> np.ndarray:
    """What `Policy.probabilities` returned, as float64, or the reason why it is no policy.

    names  The word for each action, if the caller knows the game.
    """
    probs = np.asarray(probs)
    if probs.dtype.kind not in "iuf":
        raise ValueError(f"probabilities have the type {probs.dtype}, but must be numbers")
    if probs.shape != legal.shape:
        raise ValueError(f"probabilities has shape {probs.shape}, but must have shape {legal.shape}: one row for each "
                         "decision and one column for each action")
    within, probs = sum_tolerance(probs), probs.astype(np.float64)
    for i, a in np.argwhere(~((probs >= 0) & (probs <= 1)))[:1]:
        raise ValueError(f"probabilities[{i}, {a}] is {float(probs[i, a])!r}, but must be a number from 0 to 1")
    for i, a in np.argwhere((probs != 0) & ~legal)[:1]:
        raise ValueError(f"probabilities[{i}, {a}] is {float(probs[i, a])!r}, but must be 0: "
                         f"{names[a] if names else f'action {a}'} is not legal there. Set illegal actions to 0, then "
                         "divide by the sum")
    sums = probs.sum(axis=1)
    for i in np.flatnonzero(np.abs(sums - 1) > within)[:1]:
        raise ValueError(f"probabilities[{i}] adds up to {float(sums[i])!r}, but must add up to 1 within {shown(within)}")
    return probs
