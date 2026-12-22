"""The solver face: solve, best response, NashConv, exploitability and the tabular policy."""

import _thread
import json
import pickle
import sys
import threading
import time
from dataclasses import replace
from pathlib import Path

import numpy as np
import pytest

import cardshark
from cardshark import TabularPolicy, best_response, exploitability, make_vec, nash_conv, solve
from cardshark._native import MAX_NODES, Tables

THREE = {"players": 3, "ranks": 4}
CODES = {"kuhn": ("J", "Q", "K", "A"), "leduc": ("Jh", "Js", "Qh", "Qs", "Kh", "Ks")}  # by card type
# OpenSpiel's information sets, an independent reference (task 9a), with its letters for our words.
OPENSPIEL = json.loads((Path(__file__).parents[2] / "crates/cardshark-algos/tests/data/openspiel-2.0.2.json")
                       .read_text(encoding="utf-8"))["games"]
LETTERS = {"kuhn": {"fold": "p", "check": "p", "call": "b", "bet": "b"}, "kuhn3": {"check": "k", "bet": "b", "fold": "f",
           "call": "c"}, "leduc": {"fold": "f", "check": "c", "call": "c", "bet": "r", "raise": "r"}}

# The bits of f64 that crates/cardshark-algos/tests/all/python_face.rs pins for the same figures in Rust.
UNIFORM, CFR_PLUS_50 = 0x4002_fd27_d27d_27d2, 0x3fa1_785e_1778_d1f0


def bits(evaluation):
    return int(np.float64(evaluation.value).view(np.uint64))


@pytest.fixture(scope="module")
def leduc():
    return solve("leduc", "cfr+", iterations=50)


def test_kuhn_has_its_value_and_the_uniform_policy_its_exploitability():
    solution = solve("kuhn", "cfr+", iterations=2000)
    assert abs(solution.values[0].value + 1 / 18) < 1e-3 and solution.iterations == 2000
    assert [v.measure for v in solution.values] == ["policy_value"] * 2 and solution.seed is None
    assert solution.exploitability.value == solution.nash_conv.value / 2 < 1e-3
    assert str(solution.values[0]).startswith("policy value for seat 0: -0.055")
    assert str(solution.values[0]).endswith("chips per game (exact), of the average policy of cfr+ "
                                            "after 2000 iterations")
    uniform = exploitability(TabularPolicy.uniform("kuhn"))
    assert float(uniform) == pytest.approx(11 / 24, abs=1e-15) and uniform.algorithm is None
    assert str(uniform).startswith("exploitability 0.458333 chips per game (exact)")


def test_python_gives_rusts_figures_bit_for_bit(leduc):
    assert bits(exploitability(TabularPolicy.uniform("leduc"))) == UNIFORM
    assert bits(leduc.exploitability) == CFR_PLUS_50
    assert exploitability(leduc.average_policy) == leduc.exploitability


def test_a_permuted_key_order_gives_the_same_figures(leduc):
    policy, order = leduc.average_policy, np.random.default_rng(3).permutation(936)
    permuted = TabularPolicy(policy.spec, [policy.keys[i] for i in order], policy.probs[order],
                             algorithm="cfr+", iterations=50)
    assert permuted.keys == policy.keys and np.array_equal(permuted.probs, policy.probs)
    assert exploitability(permuted) == leduc.exploitability
    assert best_response(permuted, 1) == best_response(policy, 1)


@pytest.mark.parametrize("game, variant", [("kuhn", {}), ("kuhn", THREE), ("leduc", {})])
def test_each_key_of_a_table_finds_its_row_whose_situation_shows_what_the_seat_sees(game, variant):
    policy, rng, env = TabularPolicy.uniform(game, variant), np.random.default_rng(5), make_vec(game, 50, variant, 11)
    start, slices = 0, {}
    for part in env.spec.observation_spec.fields:
        slices[part.name], start = slice(start, start + int(np.prod(part.shape))), start + int(np.prod(part.shape))
    step, games = env.reset(), 0
    while games < 1000:
        for key, mask, seen in zip(step.info_state_key, step.action_mask, step.observation):
            situation = policy.situation(policy.row(key))
            assert np.array_equal(policy.legal[policy.row(key)], mask)
            assert situation.own == (CODES[game][np.argmax(seen[slices["own card"]])],)
            shown = seen[slices["open card"]] if "open card" in slices else []
            assert situation.shown == tuple(CODES[game][i] for i in np.flatnonzero(shown))
            steps = str(situation).split(", ")  # no card of another seat among the steps:
            assert {step.split()[-2] for step in steps if step.endswith(" shown")} <= set(situation.shown)
        step = env.step([rng.choice(np.flatnonzero(mask)) for mask in step.action_mask])
        games += int(step.terminated.sum())


@pytest.mark.parametrize("game, variant, name", [("kuhn", {}, "kuhn"), ("kuhn", THREE, "kuhn3"), ("leduc", {}, "leduc")])
def test_each_situation_is_an_information_set_of_openspiel(game, variant, name):
    policy, letters, found = TabularPolicy.uniform(game, variant), LETTERS[name], {}
    for i in range(len(policy)):
        situation, steps = policy.situation(i), str(policy.situation(i)).partition("so far: ")[2].split(", ")
        assert len(situation.own) == 1 and len(situation.shown) <= 1  # the key below reads these cards only
        moves = "".join("/" if step.endswith(" shown") else letters[step.split()[-1]] for step in steps if step)
        cards = [code.replace("h", "a").replace("s", "b") for code in (*situation.own, *situation.shown, "")]
        legal = "".join(letters[policy.spec.action_spec.names[a]] for a in np.flatnonzero(policy.legal[i]))
        found[f"{situation.seat + 1}|{cards[0]}|{cards[1]}|{moves}"] = legal
    assert found == dict(map(tuple, OPENSPIEL[name]["information_sets"]))  # all distinct, legal actions equal


def test_a_policy_keeps_its_arrays_and_comes_back_from_pickle_checked(leduc):
    policy = leduc.average_policy
    loaded = pickle.loads(pickle.dumps(policy))
    assert np.array_equal(loaded.probs, policy.probs) and loaded.keys == policy.keys
    assert (loaded.algorithm, loaded.iterations, loaded.seed, len(loaded)) == ("cfr+", 50, None, 936)
    for array in (loaded.probs, loaded.legal):
        with pytest.raises(ValueError, match="read-only"):
            array[0, 0] = 0


def test_a_target_stops_at_a_check():
    for algorithm in ("dcfr", "pcfr+"):
        solution = solve("kuhn", algorithm, iterations=100_000, target=0.01)
        assert solution.iterations % 100 == 0 and solution.iterations < 100_000
        assert solution.exploitability.value <= 0.01 and solution.algorithm == algorithm


def test_hs_dcfr_runs_every_iteration_of_its_schedule():
    solution = solve("kuhn", "hs-dcfr-30", iterations=1000)
    assert (solution.algorithm, solution.iterations, solution.seed) == ("hs-dcfr-30", 1000, None)
    assert solution.exploitability.value == pytest.approx(4.352889157735e-5, abs=1e-9)  # as in tests/all/solvers.rs


@pytest.mark.parametrize("game, digest", [("kuhn", 12_356_695_907_009_974_063), ("leduc", 18_193_533_611_333_677_896)])
def test_a_seed_gives_es_mccfr_the_bits_that_rust_pins(game, digest):
    solution, found = solve(game, "es-mccfr", iterations=1000, seed=7), 0xCBF2_9CE4_8422_2325
    for byte in solution.average_policy.probs.astype("<f8").tobytes():  # FNV-1a, as in crates/.../mccfr/tests.rs
        found = (found ^ byte) * 0x0100_0000_01B3 % 2**64
    assert found == digest and (solution.seed, solution.average_policy.seed, solution.iterations) == (7, 7, 1000)


def test_without_a_seed_es_mccfr_says_which_one_the_system_chose():
    first, second = (solve("kuhn", "es-mccfr", iterations=100) for _ in range(2))
    assert first.seed != second.seed and max(first.seed, second.seed) < 2**64
    again = solve("kuhn", "es-mccfr", iterations=100, seed=first.seed)
    assert np.array_equal(again.average_policy.probs, first.average_policy.probs)
    top, cut = (solve("kuhn", "es-mccfr", iterations=100, seed=seed) for seed in (2**64 - 7, 2**32 - 7))
    assert not np.array_equal(top.average_policy.probs, cut.average_policy.probs)  # no high bit of a seed is lost


def test_es_mccfr_checks_its_target_after_every_10_000th_iteration_and_the_last():
    reached = solve("kuhn", "es-mccfr", iterations=100_000, seed=7, target=0.05)
    assert reached.iterations == 10_000 and reached.exploitability.value <= 0.05
    missed, plain = (solve("kuhn", "es-mccfr", iterations=15_000, seed=7, target=target) for target in (1e-9, None))
    assert missed.iterations == 15_000 and np.array_equal(missed.average_policy.probs, plain.average_policy.probs)


def test_other_threads_run_during_a_solve_and_ctrl_c_stops_it():
    counted, stop = [0], threading.Event()

    def count():
        while not stop.is_set():
            counted[0] += 1

    def interrupt():
        time.sleep(0.3)
        sent.append(time.perf_counter())
        _thread.interrupt_main()

    sent, threads = [], [threading.Thread(target=count), threading.Thread(target=interrupt)]
    for thread in threads:
        thread.start()
    with pytest.raises(KeyboardInterrupt):
        solve("leduc", "cfr+", iterations=10**9)
    stopped, before = time.perf_counter(), counted[0]
    stop.set()
    for thread in threads:
        thread.join()
    assert stopped - sent[0] < 0.25 and before > 1000


# Every call that lets go of the GIL, as the comments at py.detach in crates/cardshark-py name it. A new
# one gets a row here.
LETS_GO = {
    "solve": lambda: cardshark._native.solve(cardshark.solver._tree(SPEC).handle, "cfr+", 20, None, None),
    "solve, sampled": lambda: cardshark._native.solve(cardshark.solver._tree(SPEC).handle, "es-mccfr", 1000, None, 7),
    "evaluate": lambda: cardshark._native.evaluate(UNIFORM_LEDUC._tree.handle, PROBS, "nash_conv", 0),
    "tree": lambda: cardshark._native.tree("leduc", {}, "leduc"),
    "situations": lambda: cardshark._native.situations("leduc", {}),
    "Tables": lambda: Tables("leduc", {}, 4096, [7], "training", 0, 0, unfinished=UNFINISHED),
    "unfinished": lambda: TABLES.unfinished(),
}
TABLES = Tables("leduc", {}, 4096, [7], "training", 0, 0)
TABLES.step(TABLES.random_actions())
UNFINISHED = TABLES.unfinished()


@pytest.mark.parametrize("call", LETS_GO)
def test_each_long_call_lets_other_threads_run(call):
    """With a switch interval of 1000 s, the counter runs only while the call has let go of the GIL. So
    the count never moves if it holds the GIL, and moves in one of 20 calls unless the system never wakes
    the counter in time."""
    count, stop, interval = [0], threading.Event(), sys.getswitchinterval()

    def counter():
        while not stop.is_set():
            count[0] += 1
            time.sleep(0)  # lets go of the GIL

    thread, moved = threading.Thread(target=counter), False
    sys.setswitchinterval(1000)
    try:
        thread.start()
        for _ in range(20):
            before = count[0]
            LETS_GO[call]()
            if moved := count[0] > before:
                break
    finally:
        stop.set()
        thread.join()
        sys.setswitchinterval(interval)
    assert moved


def test_the_limit_on_nodes_lies_far_above_leduc_and_is_named_when_reached():
    assert cardshark.solver._tree(make_vec("leduc", 1).spec).nodes == 9457 and 9457 * 100 < MAX_NODES
    with pytest.raises(ValueError) as refused:
        cardshark._native.tree("leduc", {}, "leduc", 9456)
    assert str(refused.value) == ("the game tree of leduc has more than 9,456 nodes. Exact solving works only on "
                                  "small games: use a smaller variant")


SPEC = make_vec("leduc", 1).spec
UNIFORM_LEDUC = TabularPolicy.uniform("leduc")
KEYS, PROBS = UNIFORM_LEDUC.keys, UNIFORM_LEDUC.probs
REFUSED = [
    (lambda: solve("kuhn", "cfr", iterations=1), 'algorithm is "cfr", but must be one of "cfr+", "dcfr", '
     '"pcfr+", "hs-dcfr-30", "es-mccfr"'),
    (lambda: solve("kuhn", "es-mccfr", iterations=1, target=1, variant=THREE), "es-mccfr runs with two seats "
     'only, but kuhn with {"players": 3, "ranks": 4} has 3. Use "cfr+", "dcfr", "pcfr+" or "hs-dcfr-30"'),
    (lambda: solve("kuhn", "es-mccfr", iterations=1, seed=2**64), "seed is 18446744073709551616, but must be a "
     "whole number from 0 to 18446744073709551615"),
    (lambda: solve("kuhn", "hs-dcfr-30", iterations=9, target=0.001), "target is 0.001, but hs-dcfr-30 "
     "fixes its schedule by iterations and must run all of them. Leave target out"),
    (lambda: solve("kuhn", "cfr+", iterations=0), "iterations is 0, but must be a whole number of at "
     "least 1"),
    (lambda: solve("kuhn", "cfr+", iterations=1, target=-0.001), "target is -0.001, but must be a "
     "number above 0, in chips per game"),
    (lambda: solve("kuhn", "cfr+", iterations=1, target=1, variant=THREE), 'target is an '
     'exploitability, which only two-player zero-sum games have, but kuhn with {"players": 3, "ranks": 4} '
     "has 3 seats. Give iterations alone, then read nash_conv of the result"),
    (lambda: solve("kuhn", "cfr+", iterations=1, seed=7), "seed is 7, but cfr+ uses no random "
     "numbers, so it would change nothing. Leave seed out"),
    (lambda: solve("kuhn", "cfr+", iterations=1, seed=-1), "seed is -1, but must be a whole number "
     "from 0 to 18446744073709551615"),
    (lambda: nash_conv({}), "policy is a dict, but must be a TabularPolicy. A mapping of keys to "
     "probabilities becomes one with TabularPolicy.from_mapping(spec, rows)"),
    (lambda: best_response(TabularPolicy.uniform("leduc"), 2), "seat is 2, but must be 0 or 1: leduc "
     "has 2 seats"),
    (lambda: exploitability(TabularPolicy.uniform("kuhn", THREE)), "exploitability is defined for "
     'two-player zero-sum games, but kuhn with {"players": 3, "ranks": 4} has 3 seats. Use '
     "nash_conv(policy), the sum of the seats' gains"),
    (lambda: TabularPolicy("leduc", [], []), "spec is 'leduc', but must be a GameSpec, such as "
     "env.spec or policy.spec"),
    (lambda: TabularPolicy(SPEC, ["abc"], []), "keys[0] is 'abc', but must be bytes, such as "
     "step.info_state_key"),
    (lambda: TabularPolicy(SPEC, [b"x"], []), "keys[0] is no information state of leduc where a seat "
     "decides. Keys come from step.info_state_key, or from a policy of the same game"),
]




def changed(j, a, value, probs=PROBS):
    probs = probs.copy()
    probs[j, a] = value
    return TabularPolicy(SPEC, KEYS, probs)


REFUSED += [
    (lambda: TabularPolicy(SPEC, [KEYS[0], KEYS[0]], []), "keys[1] repeats keys[0], but each key "
     "may appear only once"),
    (lambda: TabularPolicy(SPEC, KEYS[4:], []), "the policy has 932 keys, but leduc has 936 "
     "information states. Missing: seat 0 holds Jh; nothing has happened yet, and 3 more"),
    (lambda: TabularPolicy(SPEC, KEYS, np.full((936, 5), "abc")), "probs have the type <U3, but must "
     "be numbers"),
    (lambda: TabularPolicy(SPEC, KEYS, PROBS[:, :3]), "probs has shape (936, 3), but must have shape "
     "(936, 5): one row for each key and one column for each action"),
    (lambda: changed(4, 1, np.nan), "probs[4, 1] is nan, but must be a number from 0 to 1"),
    (lambda: changed(0, 0, 0.5), "probs[0, 0] is 0.5, but must be 0: fold is not legal there "
     "(seat 0 holds Jh; nothing has happened yet)"),
    (lambda: changed(4, 1, 0.4), "probs[4] adds up to 0.9, but must add up to 1 within 1e-9 (seat 0 "
     "holds Kh; nothing has happened yet)"),
    (lambda: changed(4, 1, 0.501, PROBS.astype(np.float32)), "probs[4] adds up to 1.0009999871253967, but "
     "must add up to 1 within 6e-5 (seat 0 holds Kh; nothing has happened yet)"),
    (lambda: TabularPolicy.from_mapping(SPEC, {KEYS[4]: [0.5, 0.5]}), "the row for (seat 0 holds Kh; "
     "nothing has happened yet) has 2 numbers, but must have 5, one for each action"),
    (lambda: TabularPolicy(replace(SPEC, action_spec=replace(SPEC.action_spec, version=2)), KEYS, PROBS),
     "the spec is for another version of leduc: its action_spec.version is 2, but this version of "
     "cardshark has 1. Use the version of cardshark that made the policy, or solve again"),
    (lambda: TabularPolicy(replace(SPEC, action_spec=SPEC.to_dict()["action_spec"]), KEYS, PROBS), "spec holds "
     "the right data in the wrong types. Use env.spec or policy.spec"),
    (lambda: UNIFORM_LEDUC.row(None), "key is None, which a step has after the end of a game. Check "
     "terminated first"),
    (lambda: TabularPolicy(replace(SPEC, deck=("leduc-6", 2)), KEYS, PROBS), "the spec is for another "
     'version of leduc: its deck is ("leduc-6", 2), but this version of cardshark has ("leduc-6", 1). '
     "Use the version of cardshark that made the policy, or solve again"),
]


@pytest.mark.parametrize("call, text", REFUSED)
def test_each_refusal_says_what_is_wrong(call, text):
    with pytest.raises(ValueError) as refused:
        call()
    assert str(refused.value) == text


def test_a_two_seat_game_that_is_not_zero_sum_is_refused_for_that_reason(monkeypatch):
    # No such game is built yet, so the spec of a policy is changed.
    policy = TabularPolicy.uniform("kuhn")
    monkeypatch.setattr(policy, "spec", replace(policy.spec, payoff="general-sum"))
    with pytest.raises(ValueError, match="games, but kuhn is not zero-sum. Use nash_conv"):
        exploitability(policy)


def test_a_key_of_another_game_finds_no_row():
    with pytest.raises(KeyError) as refused:
        UNIFORM_LEDUC.row(b"x")
    assert refused.value.args == ("no row for this key: it is no information state of leduc where a "
                                  "seat decides. Use a key from a table of leduc",)
    with pytest.raises(IndexError, match="^i is 936, but must be from 0 to 935$"):
        UNIFORM_LEDUC.situation(936)


def test_a_policy_comes_from_a_mapping_and_from_float32_rows_divided_by_their_sums():
    rows = dict(zip(KEYS, PROBS.tolist()))
    assert np.array_equal(TabularPolicy.from_mapping(SPEC, rows).probs, PROBS)
    with pytest.raises(TypeError, match="^rows must be a mapping of each key to its probabilities, not list$"):
        TabularPolicy.from_mapping(SPEC, list(rows))
    softmax = np.exp(np.random.default_rng(2).normal(size=PROBS.shape).astype(np.float32)) * UNIFORM_LEDUC.legal
    probs = TabularPolicy(SPEC, KEYS, softmax / softmax.sum(axis=1, keepdims=True)).probs
    assert np.abs(probs.sum(axis=1) - 1).max() < 1e-15 and probs.dtype == np.float64
    made = cardshark.Evaluation(0.5, "chips_per_game", "gain", 0, True, "cfr+", None)  # no "after None iterations"
    assert str(made) == "gain for seat 0: 0.5 chips per game (exact), of the average policy of cfr+"
