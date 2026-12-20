"""One table, as users play it."""

import pickle

import numpy as np
import pytest

import cardshark
from cardshark import IllegalActionError, make
from cardshark._native import Tables, describe, games

# Every game, and the only variant with another number of seats.
PLAYED = [*((game, {}) for game in games()), ("kuhn", {"players": 3, "ranks": 4})]


def choose(rng, step):
    return rng.choice(np.flatnonzero(step.action_mask))


def same(one, two):
    """Whether two steps show the same, in every field."""
    assert vars(one).keys() == vars(two).keys()
    return all(np.array_equal(value, vars(two)[name]) for name, value in vars(one).items())


@pytest.mark.parametrize("game, options", PLAYED)
def test_one_table_shows_what_the_engine_plays(game, options):
    env, tables = make(game, options, 7, first_env=3), Tables(game, options, 1, [7], "training", 3, 0)
    about, rng = describe(game, options), np.random.default_rng(1)
    shape, seats = about["observation_spec"]["shape"], about["num_seats"]
    arrays = {"observation": ("float32", shape), "action_mask": ("bool", (about["action_spec"]["num_actions"],)),
              "rewards": ("float32", (seats,)), "reward_units": ("int64", (seats,)),
              "final_observation": ("float32", (seats, *shape))}
    step, row, ended = env.reset(), tables.observe(), 0
    while ended < 60:
        fields = vars(step)
        assert {name: (str(a.dtype), a.shape) for name, a in fields.items() if isinstance(a, np.ndarray)} == arrays
        assert all(fields[name].flags.writeable for name in arrays)
        for name in ("rewards", "reward_units", "terminated", "truncated", "final_observation", "final_game_number"):
            assert np.array_equal(fields[name], row[name][0])
        assert step.terminated is (step.final_game_number == ended)
        if step.terminated:
            # The engine has dealt the next game, but nobody decides until reset().
            assert not step.observation.any() and not step.action_mask.any()
            assert (step.current_player, step.game_number, step.info_state_key) == (None,) * 3
            assert step.info == {"legal_actions": {}}
            with pytest.raises(RuntimeError, match=r"the game is over. Call reset\(\) to deal the next one"):
                env.step(1)
            ended += 1
            step = env.reset()
            assert not step.terminated and not step.reward_units.any()
        assert (type(step.current_player), type(step.game_number)) == (int, int)
        for name in ("observation", "action_mask", "current_player", "game_number"):
            assert np.array_equal(getattr(step, name), row[name][0])
        assert [step.info_state_key] == tables.info_state_key()
        assert [step.info["legal_actions"]] == tables.legal_actions()
        action = choose(rng, step)
        step, row = env.step(action), tables.step([action])


def test_reset_deals_the_next_game_and_a_seed_starts_again():
    env = make("leduc", seed=7)
    first = env.reset()
    env.step(1)
    assert [env.reset().game_number for _ in range(3)] == [1, 2, 3]
    assert same(env.reset(seed=7), first) and env.seed == 7
    assert same(env.reset(seed=8), make("leduc", seed=8).reset()) and env.seed == 8
    assert env.reset().game_number == 1


def test_seed_origin_table_and_game_say_what_is_dealt():
    def cards(env):
        return b"".join(env.reset().info_state_key for _ in range(20))

    plain = cards(make("leduc", seed=7))
    others = [make("leduc", seed=8), make("leduc", seed=7, origin="evaluation"), make("leduc", seed=7, first_env=1)]
    assert len({plain, *map(cards, others)}) == 4
    later = make("leduc", None, 7, first_game=15)
    keys = [later.reset().info_state_key for _ in range(5)]
    assert plain.endswith(b"".join(keys)) and later.reset().game_number == 20
    assert (later.seed, later.origin, later.first_env, later.first_game) == (7, "training", 0, 15)
    chosen = make("leduc")
    assert cards(chosen) == cards(make("leduc", seed=chosen.seed))
    assert chosen.seed != make("leduc").seed


@pytest.mark.parametrize("action, name", [(2, "call"), (9, None), (-1, None)])
def test_an_illegal_action_does_not_move_the_game(action, name):
    env, twin = make("leduc", seed=7), make("leduc", seed=7)
    env.reset(), twin.reset()
    with pytest.raises(IllegalActionError) as caught:
        env.step(action)
    for error in (caught.value, pickle.loads(pickle.dumps(caught.value))):
        parts = (error.index, error.env_id, error.seat, error.action, error.name, error.legal_actions)
        assert parts == (None, None, 0, action, name, {"check": 1, "bet": 3})
        assert str(error) == (f"action is {action} ({name or 'no such action'}), but seat 0 may only choose "
                              "1 (check) or 3 (bet) now. The game has not moved")
    assert same(env.step(1), twin.step(1))


class Tensor:
    """Stands in for a truth value of PyTorch, which Python can use as a number."""
    dtype = "torch.bool"

    def __index__(self):
        return 1


# Without the filter, a warning of NumPy 1.26 would look like our refusal.
@pytest.mark.filterwarnings("ignore")
@pytest.mark.parametrize("action", [1.0, True, np.True_, Tensor(), "check", None, [1], np.array([1])])
def test_only_a_whole_number_is_an_action(action):
    env = make("leduc", seed=7)
    with pytest.raises(RuntimeError, match=r"no game has been dealt yet. Call reset\(\) first"):
        env.step(1)
    env.reset()
    with pytest.raises(ValueError) as caught:
        env.step(action)
    assert str(caught.value) == f"action is {action!r}, but must be a whole number"
    for number in (np.uint8(1), np.array(3)):
        env.step(number)


def test_a_step_is_read_by_name():
    step = make("kuhn", seed=7).reset()
    with pytest.raises(TypeError, match="a step cannot be unpacked. Use its names: step.observation, "):
        observation, reward, *rest = step
    assert same(pickle.loads(pickle.dumps(step)), step)


def test_the_names_for_users():
    assert all(hasattr(cardshark, name) for name in cardshark.__all__)
