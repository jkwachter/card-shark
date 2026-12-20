"""What cardshark can do so far: two small poker games, played from Python.

    python examples/demo.py

Read examples/README.md first: it says how to install cardshark and what to expect.
"""

import hashlib
import math
import platform
import sys
import time

import numpy as np

import cardshark

# The cards of each deck, in the order the observations use. The engine does not name them yet.
CARDS = {"leduc-6": "Jh Js Qh Qs Kh Ks".split(), "kuhn-4": "J Q K A".split(), "kuhn-3": "J Q K".split()}
TABLES, SEED = 250, 7
RANGE = (-0.096, -0.060)  # for the first player's average, calculated before the first run


def result(chips):
    """What a seat won or lost, in words."""
    chips = float(chips)
    if chips == 0:
        return "gets its chips back"
    return f"{'wins' if chips > 0 else 'loses'} {abs(chips):g} {'chip' if abs(chips) == 1 else 'chips'}"


def choose(rng, mask):
    """One legal action for each row, each equally likely."""
    pick = (rng.random(len(mask)) * mask.sum(axis=1)).astype(np.int64)
    return (mask.cumsum(axis=1) > pick[:, None]).argmax(axis=1)


def cards(spec, observation, name):
    """The cards that one field of an observation shows, in words."""
    start = 0
    for field in spec.observation_spec.fields:
        size = math.prod(field.shape)
        if field.name == name:
            shown = np.flatnonzero(observation[start:start + size]) % field.shape[-1]
            return " ".join(CARDS[spec.deck[0]][card] for card in shown) or "nothing"
        start += size
    return "nothing"


def in_words(env, rng):
    spec, step, words = env.spec, env.reset(), env.spec.action_spec.names
    game = spec.game_id
    print(f"\n{game}, {spec.num_seats} players, game {step.game_number}:")
    open_card = "nothing"
    while not step.terminated:
        if game == "leduc" and cards(spec, step.observation, "open card") != open_card:
            open_card = cards(spec, step.observation, "open card")
            print(f"  the open card is {open_card}")
        action = choose(rng, step.action_mask[None])[0]
        print(f"  seat {step.current_player} holds {cards(spec, step.observation, 'own card')} "
              f"and plays {words[action]}")
        step = env.step(action)
    for seat in range(spec.num_seats):
        print(f"  seat {seat} had {cards(spec, step.final_observation[seat], 'own card')} "
              f"and {result(step.rewards[seat])}")


def illegal():
    env = cardshark.make("leduc", seed=SEED)
    before = env.reset()
    print("\nAn illegal move: the first seat of Leduc tries to fold, with nothing to call.")
    try:
        env.step(before.info["legal_actions"].get("fold", 0))
    except cardshark.IllegalActionError as error:
        print(f"  refused: {error}")
    after = env.step(before.info["legal_actions"]["check"])
    print(f"  then it checks, and seat {after.current_player} decides next, as in any game.")


def kept(steps):
    env = cardshark.make_vec("leduc", TABLES, seed=SEED)
    step = env.reset()
    kept, copy, rng = step.observation, step.observation.copy(), np.random.default_rng(SEED)
    for _ in range(steps):
        step = env.step(choose(rng, step.action_mask))
    print(f"\nAn array kept while {steps * TABLES:,} more rows were played: "
          f"{'unchanged' if np.array_equal(kept, copy) else 'CHANGED'}.")


def million(hands=4_000):
    """Every table plays exactly `hands` hands that count; seats choose evenly among legal moves."""
    env, rng = cardshark.make_vec("leduc", TABLES, seed=SEED, origin="evaluation"), np.random.default_rng(SEED)
    fingerprint, columns = hashlib.blake2b(digest_size=8), list(cardshark.VecStep.__annotations__)
    played, running, total, steps = np.zeros(TABLES, np.int64), np.zeros(TABLES, np.int64), 0, 0
    start, step = time.perf_counter(), env.reset()
    while played.min() < hands:
        for name in columns:
            fingerprint.update(getattr(step, name))
        step = env.step(choose(rng, step.action_mask))
        running += step.reward_units[:, 0]  # the first player's chips, ante included
        ended = step.terminated
        total += running[ended & (played < hands)].sum()
        played[ended] += 1
        running[ended], steps = 0, steps + 1
    seconds = time.perf_counter() - start
    for name in columns:
        fingerprint.update(getattr(step, name))
    average = total / (TABLES * hands * env.spec.units_per_point)
    inside = "inside" if RANGE[0] <= average <= RANGE[1] else "OUTSIDE"
    print(f"\n{TABLES * hands:,} hands of Leduc at {TABLES} tables, seed {SEED}:")
    print(f"  fingerprint of every column of every step: {fingerprint.hexdigest()}")
    print(f"  the first player's average: {average:.4f} chips, {inside} the range {RANGE[0]:.3f} to {RANGE[1]:.3f}")
    print(f"  speed, rough: {seconds:.1f} s, {steps * TABLES / seconds:,.0f} rows a second, with choosing "
          "the moves in NumPy and the fingerprint, so this is no measurement of cardshark")
    return fingerprint.hexdigest()


def main(hands=4_000, steps=2_000):
    print(f"cardshark {cardshark.__version__}, Python {platform.python_version()}, NumPy {np.__version__}")
    rng = np.random.default_rng(SEED)
    leduc = cardshark.make("leduc", seed=SEED)
    in_words(leduc, rng)
    in_words(leduc, rng)
    in_words(cardshark.make("kuhn", {"players": 3, "ranks": 4}, seed=SEED), rng)
    illegal()
    kept(steps)
    return million(hands)


if __name__ == "__main__":
    sys.exit(main() and 0)
