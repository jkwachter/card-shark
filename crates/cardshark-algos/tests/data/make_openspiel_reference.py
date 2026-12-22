"""Writes openspiel-2.0.2.json, the reference numbers of OpenSpiel 2.0.2 (charter 03, task 9a; TS-4).

    python ci/openspiel.py crates/cardshark-algos/tests/data/make_openspiel_reference.py

Runs only inside the image of ci/openspiel.py, never in the check. Everything is written
in the names of our conformance lists (crates/cardshark-games/tests/conformance/data),
as fixed before the first run in the Auditor's conventions (sha256 e4a9fa1f...) and
their addendum 1 (sha256 5f760d4d...). Two runs give the same bytes.
"""
import importlib.metadata
import json
import sys
from pathlib import Path

import pyspiel
from open_spiel.python import policy as policies
from open_spiel.python.algorithms import cfr, exploitability, expected_game_score

OUT = Path(__file__).with_name("openspiel-2.0.2.json")
GAMES = {"kuhn": "kuhn_poker(players=2)", "kuhn3": "kuhn_poker(players=3)",
         "leduc": "leduc_poker(players=2,action_mapping=False,suit_isomorphism=False,starting_player=0)"}
LIMITS = {"kuhn_value": 1e-9, "fixed_policies": 1e-6, "cfr_plus": 1e-6, "chance": 1e-12, "returns": 0,
          "histories_and_information_sets": "equal as sets",
          "a_gap": "explained only by a cumulative regret within 1e-12 of 0, printed with its key and iteration, "
                   "entered under 'explained' after review; a limit is never widened (addendum 1, A1)"}
FORMAT = {"history": "[cards, moves, chance, returns]: cards are the deal in seat order, then Leduc's board; moves are "
                     "letters, '/' between Leduc's rounds",
          "information_set": "[key, legal letters in action order]; key = seat (from 1) | own card | board or '' | moves",
          "letters": "Leduc f fold, c call, r raise; Kuhn p pass, b bet; three-player Kuhn k check, b bet, f fold, c call",
          "rounding": "significant digits: chance and the Kuhn value 15, NashConv and exploitability 12, probabilities 10; "
                      "regrets unrounded",
          "left_out": "the average policy at iteration 1 (uniform by construction) and Leduc's cumulative regrets "
                      "(review REV-AUD-09a-references, part 2)"}


def r(x, digits):
    return float(f"{x:.{digits}g}")


def card(game, c):
    return ("JQK"[c // 2] + "ab"[c % 2]) if game == "leduc" else "JQKA"[c]


def act(game, a, bet_before):
    """OpenSpiel's action as the letter of our lists' name (conventions D1)."""
    if game == "leduc":
        return "fcr"[a]
    if game == "kuhn":
        return "pb"[a]
    return ("fc" if bet_before else "kb")[a]


def walk(game, g):
    """Every terminal history and every information set, with OpenSpiel's information-state string of each."""
    histories, infosets, n = [], {}, g.num_players()

    def go(state, cards, rounds, chance):
        moves = "/".join(rounds)
        if state.is_terminal():
            returns = state.returns()
            assert all(x == int(x) for x in returns), returns
            histories.append([" ".join(cards), moves, r(chance, 15), [int(x) for x in returns]])
            return
        if state.is_chance_node():
            for a, p in state.chance_outcomes():
                go(state.child(a), cards + [card(game, a)], rounds + [""] * (len(cards) >= n), chance * p)
            return
        seat = state.current_player()
        names = {a: act(game, a, "b" in rounds[0]) for a in state.legal_actions()}
        key = f"{seat + 1}|{cards[seat]}|{cards[n] if len(cards) > n else ''}|{moves}"
        assert infosets.setdefault(state.information_state_string(seat), (key, names)) == (key, names), key
        for a in state.legal_actions():
            go(state.child(a), cards, rounds[:-1] + [rounds[-1] + names[a]], chance)

    go(g.new_initial_state(), [], [""], 1.0)
    keys = [key for key, _ in infosets.values()]
    assert len(set(keys)) == len(keys), "two OpenSpiel information states map to one of ours"
    return sorted(histories), infosets


def last_action(g):
    p = policies.TabularPolicy(g)
    for s, row in zip(p.states, p.action_probability_array):
        row[:] = 0
        row[s.legal_actions()[-1]] = 1
    return p


def measure(g, p):
    out = {"nash_conv": r(exploitability.nash_conv(g, p), 12)}
    if g.num_players() == 2:
        out["exploitability"] = r(exploitability.exploitability(g, p), 12)
    return out


def by_key(infosets, table, digits=None):
    """{OpenSpiel information state: {action number: value}} as [our key, {our letter: value}] rows, sorted by key."""
    return sorted([key, {names[a]: float(v) if digits is None else r(v, digits) for a, v in sorted(table[s].items()) if a in names}]
                  for s, (key, names) in infosets.items())


def cfr_plus(g, infosets, steps, regrets):
    """CFR+ exactly as OpenSpiel runs it (conventions: seven steps), measured at the given iterations."""
    solver, out = cfr.CFRPlusSolver(g), []
    for t in range(1, max(steps) + 1):
        solver.evaluate_and_update_policy()
        if t in steps:
            average = solver.average_policy()
            entry = {"iteration": t} | measure(g, average)
            if t in (10, 100):
                entry["average_policy"] = by_key(infosets, {s: dict(enumerate(average.policy_for_key(s))) for s in infosets}, 10)
            if t in regrets:
                entry["cumulative_regret"] = by_key(infosets, {s: dict(solver._info_state_nodes[s].cumulative_regret) for s in infosets})
            out.append(entry)
    return out


def main():
    report = {"source": {
        "release": "open_spiel 2.0.2", "wheel": "open_spiel-2.0.2-cp311-cp311-manylinux_2_27_x86_64.manylinux_2_28_x86_64.whl",
        "wheel_sha256": "21f2d582e423ee2f5c8eb2119f84f8a236c04e243dce5a31be56e2a36634c92a",
        "installed": importlib.metadata.version("open_spiel"), "python": sys.version.split()[0],
        "image": "cardshark-openspiel:ef2ee3e02c44", "image_id": "c32c40c6aa93",
        "conventions_sha256": "e4a9fa1f45c07ce6a7c3b263b0d58575d896b650306e242b9763f04092572ad2",
        "addendum_1_sha256": "5f760d4d8bdf627a12a852c78e9346e44603aecf30f2e41b66b32565c302ad33",
        "made_by": "crates/cardshark-algos/tests/data/make_openspiel_reference.py"},
        "limits": LIMITS, "format": FORMAT, "explained": [], "games": {}}
    for game, spec in GAMES.items():
        g = pyspiel.load_game(spec)
        histories, infosets = walk(game, g)
        fixed = {"uniform": policies.UniformRandomPolicy(g), "first_action": policies.FirstActionPolicy(g), "last_action": last_action(g)}
        entry = {"parameters": g.get_parameters(), "histories": histories,
                 "information_sets": sorted([key, "".join(names.values())] for key, names in infosets.values()),
                 "policies": {name: measure(g, p) for name, p in fixed.items()}}
        if game == "kuhn":
            optimal = policies.pyspiel_policy_to_python_policy(g, pyspiel.kuhn_poker.get_optimal_policy(0.2))
            entry["equilibrium_alpha_0.2"] = {"value_seat_1": r(expected_game_score.policy_value(g.new_initial_state(), [optimal] * 2)[0], 15)} | measure(g, optimal)
        steps = {"kuhn": [1, 2, 3, 10, 100], "leduc": [1, 2, 3, 10, 100, 1000], "kuhn3": [1, 10, 100]}[game]
        entry["cfr_plus"] = cfr_plus(g, infosets, steps, set() if game == "leduc" else {1, 10, 100})
        report["games"][game] = entry
    lines = ["{"]
    for i, (key, value) in enumerate(report.items()):
        lines.append(f' "{key}": ' + dump(value, 1) + ("," if i < len(report) - 1 else ""))
    OUT.write_text("\n".join(lines) + "\n}\n", encoding="utf-8", newline="\n")
    print(OUT.name, "written")


def dump(value, depth):
    """One list entry per line below the games, so that a change shows as a line."""
    if isinstance(value, dict) and depth < 3:
        inner = [f'{" " * (depth + 1)}{json.dumps(k)}: {dump(v, depth + 1)}' for k, v in value.items()]
        return "{\n" + ",\n".join(inner) + "\n" + " " * depth + "}"
    if isinstance(value, list) and value and isinstance(value[0], (dict, list)):
        return "[\n" + ",\n".join(" " * (depth + 1) + json.dumps(v, sort_keys=True) for v in value) + "\n" + " " * depth + "]"
    return json.dumps(value, sort_keys=True)


if __name__ == "__main__":
    main()
