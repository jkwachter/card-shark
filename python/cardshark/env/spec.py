"""What is being played, as plain data."""

from dataclasses import asdict, dataclass, replace
from types import MappingProxyType


@dataclass(frozen=True)
class FieldSpec:
    """A part of an observation. `about` says what its numbers mean."""

    name: str
    shape: tuple[int, ...]
    about: str


@dataclass(frozen=True)
class ObservationSpec:
    """How an observation is built."""

    shape: tuple[int, ...]
    version: int
    fields: tuple[FieldSpec, ...]


@dataclass(frozen=True)
class ActionSpec:
    """What each action number means: `names[number]` is the word for it."""

    num_actions: int
    version: int
    names: tuple[str, ...]


@dataclass(frozen=True)
class GameSpec:
    """What is being played. The seed and the number of tables belong to the run, not to the game.

    game_id                  The name that `make` takes.
    variant                  Every option of the game with its value, defaults included.
    deck                     The deck and its version, such as ("leduc-6", 1).
    num_seats                How many seats take part.
    units_per_point          How many units of `reward_units` make one chip or point.
    return_bounds_units      For each seat, the least and the most it can win in one game, in units.
    payoff                   How the results of the seats are related, such as "zero-sum".
    observation_spec         `shape`, `version` and `fields` of an observation.
    action_spec              `num_actions`, `version` and `names` of the actions.
    info_state_key_version   The version of the key format.

    Two specs are equal if they describe the same game, played by the same rules. Store `to_dict()`
    beside policies and keys, because neither says which game it belongs to.
    """

    game_id: str
    variant: MappingProxyType  # read-only, so that no stored spec names another game
    deck: tuple[str, int]
    num_seats: int
    units_per_point: int
    return_bounds_units: tuple[tuple[int, int], ...]
    payoff: str
    observation_spec: ObservationSpec
    action_spec: ActionSpec
    info_state_key_version: int

    def to_dict(self) -> dict:
        """The same as plain dicts, for example for a JSON file."""
        return asdict(replace(self, variant=dict(self.variant)))

    def __reduce__(self):  # A read-only mapping cannot be pickled itself.
        return read, (self.to_dict(),)


def read(data) -> GameSpec:
    """From what the engine says about a game."""
    seen, action = data["observation_spec"], data["action_spec"]
    seen = seen | {"fields": tuple(FieldSpec(**part) for part in seen["fields"])}
    parts = {"observation_spec": ObservationSpec(**seen), "action_spec": ActionSpec(**action)}
    return GameSpec(**data | parts | {"variant": MappingProxyType(dict(data["variant"]))})
