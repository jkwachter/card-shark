"""Many tables side by side."""

import copy
import pickle

import numpy as np
import pytest

from cardshark import IllegalActionError, StaleStepError, VecStep, make, make_vec
from cardshark._native import games

PLAYED = [*((game, {}) for game in games()), ("kuhn", {"players": 3, "ranks": 4})]
OLD_GAME = ("rewards", "reward_units", "terminated", "truncated", "final_observation", "final_game_number")
NOW = ("observation", "action_mask", "current_player", "game_number")


def choose(rng, step):
    return [rng.choice(np.flatnonzero(mask)) for mask in step.action_mask]


def same(one, two):
    """Whether two steps show the same, in every field that was read."""
    assert vars(one).keys() == vars(two).keys()
    return all(np.array_equal(value, vars(two)[name]) for name, value in vars(one).items() if name != "_now")


@pytest.mark.parametrize("game, options", PLAYED)
@pytest.mark.parametrize("seed, first_env", [(7, 5), ([9, 8, 7], 0)])
def test_every_table_plays_the_games_of_make(game, options, seed, first_env):
    where = {"origin": "evaluation", "first_game": 2}
    many = make_vec(game, 3, options, seed, first_env=first_env, **where)
    alone = [make(game, options, 7, first_env=5 + i, **where) if seed == 7 else make(game, options, seed[i], **where)
             for i in range(3)]
    rng, step, rows = np.random.default_rng(1), many.reset(), [env.reset() for env in alone]
    assert list(vars(step)) == [name for name in VecStep.__annotations__] + ["_now"]
    finished = 0
    for _ in range(150):
        assert (step.env_id == [0, 1, 2]).all()
        for i, env in enumerate(alone):
            for name in OLD_GAME:
                assert np.array_equal(getattr(step, name)[i], getattr(rows[i], name))
            if rows[i].terminated:  # The row already shows the next game.
                finished += 1
                rows[i] = env.reset()
            for name in NOW:
                assert np.array_equal(getattr(step, name)[i], getattr(rows[i], name))
            assert step.info_state_key[i] == rows[i].info_state_key
            assert step.info["legal_actions"][i] == rows[i].info["legal_actions"]
        actions = choose(rng, step)
        step, rows = many.step(np.array(actions)), [env.step(a) for env, a in zip(alone, actions)]
    assert finished > 90


def test_reset_deals_a_new_game_everywhere_and_a_seed_starts_again():
    env = make_vec("leduc", 4, seed=7)
    first = env.reset()
    assert (env.num_envs, env.seed, first.game_number.tolist()) == (4, 7, [0] * 4)
    for _ in range(6):
        step = env.step([1] * 4)
    assert (env.reset().game_number == step.game_number + 1).all()
    assert same(env.reset(seed=7), first)
    env.reset(seed=(1, 2, 3, 4))
    assert env.seed == (1, 2, 3, 4) and env.reset().game_number.tolist() == [1] * 4


def test_keys_and_words_can_be_read_until_the_tables_move():
    env, twin = make_vec("leduc", 4, seed=7), make_vec("leduc", 4, seed=7)
    step, read = env.reset(), twin.reset()
    keys, words = read.info_state_key, read.info
    copies = [copy.copy(step), copy.deepcopy(step), pickle.loads(pickle.dumps(step))]
    assert "info" not in vars(step) and "info_state_key" not in str(step) + str(vars(step))
    for late in copies:  # Copying computes nothing, and a copy has no tables to ask.
        assert np.array_equal(late.observation, step.observation)
        with pytest.raises(StaleStepError):
            late.info
    with pytest.raises(IllegalActionError, match=r"actions\[2\] is 2 \(call\), but .* No table has moved"):
        env.step([1, 1, 2, 1])
    with pytest.raises(ValueError, match="actions have shape"):
        env.step([1])
    assert step.info_state_key == keys  # A refused call moves nothing.
    for move in (lambda: env.step([1] * 4), env.reset, lambda: env.reset(seed=7)):
        late = move()
        move()
        for name in ("info_state_key", "info"):
            with pytest.raises(StaleStepError, match="the tables of this step have moved on"):
                getattr(late, name)
    assert (read.info_state_key, read.info) == (keys, words)
    twin.step([1] * 4)
    assert (read.info_state_key, read.info) == (keys, words)  # Once read, they stay, also in a copy.
    assert pickle.loads(pickle.dumps(read)).info_state_key == keys


def test_after_an_interruption_an_old_step_gives_no_other_keys():
    env = make_vec("leduc", 4, seed=7)
    step, tables = env.reset(), env._tables

    class Interrupted:
        def step(self, actions):
            tables.step(actions)
            raise KeyboardInterrupt

    env._tables = Interrupted()
    with pytest.raises(KeyboardInterrupt):
        env.step([1] * 4)
    with pytest.raises(StaleStepError):
        step.info_state_key
