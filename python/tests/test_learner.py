"""What a learner needs to know about a game, and the first learner that uses it."""

import copy
import json
import pickle

import numpy as np
import pytest

from cardshark import make, make_vec
from cardshark._native import describe, games

PLAYED = [*((game, {}) for game in games()), ("kuhn", {"players": 3, "ranks": 4})]


@pytest.mark.parametrize("game, options", PLAYED)
def test_the_spec_is_what_the_engine_says(game, options):
    spec = make(game, options).spec
    assert spec.to_dict() == describe(game, options)
    stored = json.loads(json.dumps(spec.to_dict()))
    again = make_vec(stored["game_id"], 2, stored["variant"])
    assert again.spec == spec and again.reset().observation.shape == (2, *spec.observation_spec.shape)
    others = [make(*other).spec for other in PLAYED if other != (game, options)]
    assert spec not in others
    assert spec.action_spec.names[spec.action_spec.num_actions - 1] and spec.observation_spec.fields[0].about
    with pytest.raises(AttributeError):
        spec.num_seats = 5
    with pytest.raises(TypeError):
        spec.variant["players"] = 5
    assert pickle.loads(pickle.dumps(spec)) == copy.deepcopy(spec) == spec


def probabilities(weights, step):
    """Of a linear policy, over the legal actions."""
    logits = np.where(step.action_mask, step.observation @ weights, -np.inf)
    powers = np.exp(logits - logits.max(axis=1, keepdims=True))
    return powers / powers.sum(axis=1, keepdims=True)


def sample(rng, chances):
    return (chances.cumsum(axis=1) > rng.random((len(chances), 1))).argmax(axis=1)


def reinforce(game, options, num_envs=256, length=16, updates=30, rate=1.0):
    """REINFORCE by self-play, for any game and any number of seats."""
    env, rng = make_vec(game, num_envs, options, seed=7), np.random.default_rng(1)
    spec, rows = env.spec, np.arange(num_envs)
    weights = np.zeros((spec.observation_spec.shape[0], spec.action_spec.num_actions))
    step = env.reset()
    for _ in range(updates):
        seen, seats, errors, rewards, ended = [], [], [], [], []
        for _ in range(length):
            chances = probabilities(weights, step)
            actions = sample(rng, chances)
            seen.append(step.observation)
            seats.append(step.current_player)  # who decides: read it BEFORE the step
            errors.append(np.eye(chances.shape[1])[actions] - chances)
            step = env.step(actions)
            rewards.append(step.reward_units / spec.units_per_point)
            ended.append(step.terminated | step.truncated)
        result, gradient = np.zeros((num_envs, spec.num_seats)), np.zeros_like(weights)
        for t in reversed(range(length)):
            result = rewards[t] + np.where(ended[t][:, None], 0, result)
            gradient += seen[t].T @ (errors[t] * result[rows, seats[t]][:, None])
        weights += rate * gradient / (num_envs * length)
    return weights


def against_chance(game, options, weights, steps=100, num_envs=256):
    """What the policy wins for each game against seats that play at random, in points."""
    env, rng = make_vec(game, num_envs, options, seed=8, origin="evaluation"), np.random.default_rng(2)
    step, rows, won, finished = env.reset(), np.arange(num_envs), 0, 0
    ours = rows % env.spec.num_seats
    for _ in range(steps):
        chance = step.action_mask / step.action_mask.sum(axis=1, keepdims=True)
        is_ours = (step.current_player == ours)[:, None]
        step = env.step(sample(rng, np.where(is_ours, probabilities(weights, step), chance)))
        won += step.rewards[rows, ours].sum()
        finished += step.terminated.sum()
    return won / finished


@pytest.mark.parametrize("game, options", PLAYED)
def test_a_learner_wins_against_chance(game, options):
    # Whoever credits the seat that decides after the step loses 0.2 points or more.
    assert against_chance(game, options, reinforce(game, options)) > 0.1
