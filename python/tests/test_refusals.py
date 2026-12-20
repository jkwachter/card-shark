"""What `make`, `make_vec` and `reset` refuse, and in which words."""

import numpy as np
import pytest

from cardshark import BuffersExhausted, make, make_vec

def make_kuhn(*given, **named):
    return make("kuhn", *given, **named)


def four(**named):
    return make_vec("kuhn", 4, **named)


# Without the filter, a warning of NumPy 1.26 would look like our refusal.
@pytest.mark.filterwarnings("ignore")
@pytest.mark.parametrize("call, named, text", [
    (make, {"game_id": "Kuhn"}, 'there is no game "Kuhn"; there are: kuhn, leduc'),
    (make, {"game_id": "Kuhn", "players": 3}, 'there is no game "Kuhn"; there are: kuhn, leduc'),
    (make_kuhn, {"sed": 7},
     'make has no argument "sed"; it takes game_id, variant, seed, origin, first_env, first_game, max_held_mb'),
    (four, {"players": 3, "sed": 7},
     'make_vec has no argument "sed"; it takes game_id, num_envs, variant, seed, origin, first_env, first_game, max_held_mb'),
    (make_kuhn, {"variant": "3p"}, "variant is '3p', but must be a mapping such as " '{"players": 3, "ranks": 4}'),
    (make_kuhn, {"origin": "eval"}, "origin is 'eval', but must be \"training\" or \"evaluation\""),
    (make_kuhn, {"seed": -1}, "seed is -1, but must be a whole number from 0 to 18446744073709551615"),
    (make_kuhn, {"seed": True}, "seed is True, but must be a whole number from 0 to 18446744073709551615"),
    (make_kuhn, {"first_game": 2**48}, "first_game is 281474976710656, but must be a whole number from 0 to 281474976710655"),
    (make_kuhn, {"first_env": 2**32}, "first_env is 4294967296, but must be a whole number from 0 to 4294967295"),
    (four, {"first_env": 2**32 - 3},
     "first_env is 4294967293, but must be a whole number from 0 to 4294967292, so that 4 tables fit"),
    (four, {"seed": [1, 2, 3]}, "seed has 3 numbers, but must be one number, or one for each table (4)"),
    (four, {"seed": [1, 2, 2.0, 3]}, "seed[2] is 2.0, but must be a whole number from 0 to 18446744073709551615"),
    (four, {"seed": [1, 2, 3, 2]}, "seed[3] is 2, but must differ from seed[1], or both tables play the same games"),
    (four, {"seed": [1, 2, 3, 4], "first_env": 4}, "first_env is 4, but must be 0 if each table has its own seed"),
])
def test_the_words_of_every_refusal(call, named, text):
    with pytest.raises(ValueError) as caught:
        call(**named)
    assert str(caught.value) == text


@pytest.mark.parametrize("number", [0, 2**32, 2.0, None])
def test_the_number_of_tables_is_checked(number):
    with pytest.raises(ValueError, match=r"num_envs is .*, but must be a whole number from 1 to 4294967295$"):
        make_vec("kuhn", number)


def test_an_option_as_a_keyword_names_the_whole_cure():
    start = 'make has no argument "players". Options of the game go into variant: variant={'
    with pytest.raises(ValueError, match='"ranks": 4$') as of_the_game:
        make("kuhn", {"players": 3})
    with pytest.raises(ValueError) as caught:
        make("kuhn", players=3)
    assert str(caught.value) == f'{start}"players": 3}}\n{of_the_game.value}'
    with pytest.raises(ValueError) as caught:
        make("kuhn", {"ranks": 4}, players=3)
    assert str(caught.value) == start + '"ranks": 4, "players": 3}'


def test_options_arrive_and_are_refused_by_the_game():
    assert make("kuhn", {"players": 3, "ranks": np.int64(4)}).reset().rewards.shape == (3,)
    with pytest.raises(ValueError, match='option "ante" is 2.0, but must be a whole number'):
        make_vec("kuhn", 4, {"ante": 2.0})


def test_one_number_is_one_seed_also_in_a_list():
    assert make_vec("kuhn", 1, seed=[7]).seed == four(seed=np.array([7])).seed == 7
    assert four(seed=range(4)).seed == (0, 1, 2, 3)


def test_a_refused_reset_changes_nothing():
    later = four(seed=7, first_game=5000)
    with pytest.raises(RuntimeError, match=r"no game has been dealt yet. Call reset\(\) first"):
        later.step([1] * 4)
    step = later.reset()
    with pytest.raises(ValueError) as caught:
        later.reset(seed=7)
    assert str(caught.value) == ("reset(seed=7) would go back to game 0, but this environment began at game 5000. "
                                 "Call reset() for the next game, or make a new environment")
    assert later.seed == 7 and (later.reset().game_number == step.game_number + 1).all()
    env, twin = four(seed=7), four(seed=7)
    env.reset(), twin.reset()
    with pytest.raises(ValueError, match="seed is 1.5, but must be"):
        env.reset(seed=1.5)
    assert env.seed == 7 and env.step([1] * 4).info_state_key == twin.step([1] * 4).info_state_key


@pytest.mark.filterwarnings("ignore")
def test_a_limit_on_held_arrays_is_passed_on():
    for wrong in (0, True, 1.5, "8"):
        with pytest.raises(ValueError, match=f"max_held_mb is {wrong!r}, but must be a whole number from 1 to "):
            four(max_held_mb=wrong)
    with pytest.raises(ValueError, match="max_held_mb is 1, but must be at least"):
        make_vec("leduc", 4096, max_held_mb=1)
    env, held = make_vec("leduc", 4096, max_held_mb=50), []
    with pytest.raises(BuffersExhausted, match="max_held_mb is 50. Keep fewer steps"):
        for _ in range(100):  # 3.3 MB a step
            held.append(env.reset())
    assert 10 <= len(held) < 20 and make("kuhn", max_held_mb=None).reset()


@pytest.mark.parametrize("call", ["reset", "step"])
@pytest.mark.parametrize("env", [lambda: make("kuhn", seed=7), lambda: make_vec("kuhn", 2, seed=7)])
def test_the_warning_on_held_arrays_names_the_callers_line(env, call):
    env = env()
    held = [env.reset() for _ in range(1025)]  # it warns once more than 1,024 steps are held
    with pytest.warns(UserWarning, match="you still hold arrays of 1025 earlier steps") as warned:
        held.append(env.reset() if call == "reset" else env.step([1, 1] if hasattr(held[0], "env_id") else 1))
    assert warned[0].filename == __file__
