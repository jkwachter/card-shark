"""What Python is told about a game, and how its options are read."""

import json

import numpy as np
import pytest

from cardshark._native import Tables, describe, games

# Every game as it is by default.
PLAYED = [(game, {}) for game in games()]
# Three players get no observation yet. Once they do, they belong to PLAYED.
DESCRIBED = [*PLAYED, ("kuhn", {"players": 3, "ranks": 4})]


def test_the_defaults_of_every_game():
    """A published default never changes, and no game is left out."""
    assert list(games().items()) == [
        ("kuhn", {"players": 2, "ranks": 3, "suits": 1, "ante": 1, "raise_sizes": (1,), "raise_caps": (1,)}),
        ("leduc", {"players": 2, "ranks": 3, "suits": 2, "ante": 1, "raise_sizes": (2, 4), "raise_caps": (2, 2)}),
    ]
    with pytest.raises(ValueError) as error:
        describe("", {})
    assert str(error.value) == f'there is no game ""; there are: {", ".join(games())}'


def test_a_whole_description():
    spec = describe("kuhn", {})
    fields = spec["observation_spec"].pop("fields")
    assert sum(int(np.prod(field["shape"])) for field in fields) == 25
    assert all(list(field) == ["name", "shape", "about"] and field["name"] and field["about"] for field in fields)
    assert spec == {
        "game_id": "kuhn",
        "variant": games()["kuhn"],
        "deck": ("kuhn-3", 1),
        "num_seats": 2,
        "units_per_point": 1,
        "return_bounds_units": ((-2, 2), (-2, 2)),
        "payoff": "zero-sum",
        "observation_spec": {"shape": (25,), "version": 1},
        "action_spec": {"num_actions": 5, "version": 1, "names": ("fold", "check", "call", "bet", "raise")},
        "info_state_key_version": 1,
    }


@pytest.mark.parametrize("game, options", PLAYED)
def test_the_description_fits_what_is_played(game, options):
    spec = describe(game, options)
    tables = Tables(game, options, 16, [7], "training", 0, 0)
    step, (seats, shape) = tables.observe(), (spec["num_seats"], spec["observation_spec"]["shape"])
    assert step["observation"].shape == (16, *shape)
    assert step["action_mask"].shape == (16, spec["action_spec"]["num_actions"])
    assert step["rewards"].shape == (16, seats) == (16, len(spec["return_bounds_units"]))
    least, most = np.array(spec["return_bounds_units"]).T
    for _ in range(500):
        step = tables.step(tables.random_actions())
        units = step["reward_units"]
        assert ((least <= units) & (units <= most)).all()
        assert (step["rewards"] == (units / spec["units_per_point"]).astype("float32")).all()


@pytest.mark.parametrize("game, options", DESCRIBED)
def test_a_description_survives_a_file_and_gives_the_same_game(game, options):
    spec = describe(game, options)
    assert spec["variant"] == games()[game] | options
    assert spec["num_seats"] == len(spec["return_bounds_units"]) == spec["variant"].get("players", spec["num_seats"])
    stored = json.loads(json.dumps(spec))
    assert describe(stored["game_id"], stored["variant"]) == spec  # its lists were tuples
    assert describe(game, spec["variant"]) == spec


def test_options_may_have_any_whole_type():
    options = {"players": np.int8(2), "ranks": np.uint64(3), "raise_sizes": [np.int32(1)]}
    spec = describe("kuhn", options)
    assert spec == describe("kuhn", {})
    assert type(spec["variant"]["players"]) is int


def test_all_problems_are_named_at_once():
    options = {"players": 2.0, "colour": "red", "suits": 5, "raise_sizes": (1, True), "ranks": [], 4: 1}
    for call in (lambda: describe("leduc", options), lambda: Tables("leduc", options, 1, [7], "training", 0, 0)):
        with pytest.raises(ValueError) as error:
            call()
        first, *problems = str(error.value).split("\n")
        assert first == '"leduc" cannot be played like this:'
        known = "there are: players, ranks, suits, ante, raise_sizes, raise_caps"
        for problem, start in zip(problems, [
            'option "players" is 2.0, but must be a whole number from 2 to 6',
            f'there is no option "colour"; {known}',
            'option "suits" is 5, but must be a whole number from 1 to 4',
            'option "raise_sizes" is (1, True), but must be a list of 1 to 4 whole numbers, each from 1 to 1000',
            'option "ranks" is [], but must be a whole number from 2 to 13',
            f'there is no option "4"; {known}',
        ], strict=True):
            assert problem.startswith(f"- {start}")


class Tensor:
    """A truth value as PyTorch has it, which Python can use as a whole number."""

    dtype = "torch.bool"

    def __index__(self):
        return 1


@pytest.mark.filterwarnings("ignore")  # NumPy 1.26 takes np.True_ as 1 and only warns
@pytest.mark.parametrize("value", [True, np.True_, Tensor(), 2.0, "2", None, 2**70, [2], b"2"])
def test_only_a_whole_number_is_a_number(value):
    with pytest.raises(ValueError, match='option "ante" is .*, but must be a whole number from 1 to 1000'):
        describe("leduc", {"ante": value})
    with pytest.raises(ValueError, match='option "raise_caps" is .*, but must be a list of'):
        describe("leduc", {"raise_caps": [value, 2]})
