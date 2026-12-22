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


# Env asks for the key after the step, so an interruption there counts too.
@pytest.mark.parametrize("call, actions, where", [(make, 1, "step"), (make, 1, "info_state_key"),
                                                  (lambda *given, **named: make_vec(*given, 4, **named), [1] * 4, "step")])
def test_after_an_interruption_nothing_goes_on_without_reset(call, actions, where):
    env = call("leduc", seed=7)
    step, tables = env.reset(), env._tables

    class Interrupted:
        def __getattr__(self, name):
            def interrupted(*arguments):
                result = getattr(tables, name)(*arguments)
                if name == where:
                    raise KeyboardInterrupt
                return result
            return interrupted

    env._tables = Interrupted()
    with pytest.raises(KeyboardInterrupt):
        env.step(actions)
    env._tables = tables
    with pytest.raises(RuntimeError, match=r"an earlier call was interrupted or still runs, .* Call reset\(\) to go on"):
        env.step(actions)
    if call is not make:
        with pytest.raises(StaleStepError):
            step.info_state_key
        with pytest.raises(RuntimeError, match="interrupted"):
            env._unfinished()
    assert (np.asarray(env.reset().game_number) == 1).all() and env.step(actions)


@pytest.mark.parametrize("seed, first_env", [(7, 5), (range(20, 84), 0)])
def test_another_environment_goes_on_with_unfinished_games(seed, first_env):
    one, two = (make_vec("leduc", 64, seed=seed, first_env=first_env) for _ in range(2))
    with pytest.raises(RuntimeError, match="no game has been dealt yet"):
        one._unfinished()
    rng, step = np.random.default_rng(1), one.reset()
    for _ in range(9):
        step = one.step(choose(rng, step))
    assert step.terminated.any() and not step.terminated.all()
    saved = one._unfinished()
    with pytest.raises(ValueError):
        two._go_on(saved | {"format": 0})
    twin = two._go_on(saved)
    assert all(np.array_equal(getattr(twin, name), getattr(step, name)) for name in NOW)
    assert twin.info_state_key == step.info_state_key and not any(getattr(twin, name).any() for name in OLD_GAME[:-1])
    for _ in range(30):
        actions = choose(rng, step)
        step, twin = one.step(actions), two.step(actions)
        assert same(step, twin)
    assert same(one.reset(), two.reset()) and same(one.reset(seed), two.reset(seed))


def test_if_going_on_fails_at_the_end_the_old_games_go_on(monkeypatch):
    class Full:
        def observe(self):
            raise MemoryError

    env = make_vec("leduc", 4, seed=7)
    env.reset()
    saved = env._unfinished()
    keys = env.step([1] * 4).info_state_key
    now = env._unfinished()
    monkeypatch.setattr(env, "_start", lambda seed, unfinished: (seed, Full()))
    with pytest.raises(MemoryError):
        env._go_on(saved)
    assert env._unfinished() == now != saved and env._tables.info_state_key() == keys


def test_a_seat_also_wins_through_the_steps_of_others():
    env, rng = make_vec("leduc", 64, seed=7), np.random.default_rng(1)
    step, running, others = env.reset(), np.zeros((64, 2), np.int64), 0
    for _ in range(200):
        decided = step.current_player
        step = env.step(choose(rng, step))
        running += step.reward_units
        ended = step.terminated
        others += np.count_nonzero(step.reward_units[ended, 1 - decided[ended]])
        assert not running[ended].sum(axis=1).any()
        running[ended] = 0
    assert others > 500  # every finished game: what one seat wins, the other loses


def test_options_are_copied_when_the_tables_are_set_up():
    options = {"players": 3, "ranks": 4}
    env, twin = make_vec("kuhn", 2, options, seed=7), make_vec("kuhn", 2, dict(options), seed=7)
    options["players"] = 2
    assert env.reset(seed=7).reward_units.shape == (2, 3)
    assert env.reset(seed=7).info_state_key == twin.reset().info_state_key
