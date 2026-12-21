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


def card(game, c):
    return ("JQK"[c // 2] + "ab"[c % 2]) if game == "leduc" else "JQKA"[c]


def act(game, state, a, bet_before):
    """OpenSpiel's action in our lists' names (conventions D1)."""
    if game == "leduc":
        return ("fold", "call", "raise")[a]
    if game == "kuhn":
        return ("pass", "bet")[a]
    return (("fold", "call") if bet_before else ("check", "bet"))[a]


def walk(game, g):
    """Every terminal history and every information set, with OpenSpiel's information-state string of each."""
    histories, infosets = [], {}

    def go(state, deal, board, rounds, chance):
        if state.is_terminal():
            h = {"deal": deal, "chance": chance, "returns": state.returns()}
            if game == "leduc":
                h |= {"board": board, "rounds": rounds}
            else:
                h["steps"] = rounds[0]
            histories.append(h)
            return
        if state.is_chance_node():
            for a, p in state.chance_outcomes():
                if len(deal) < g.num_players():
                    go(state.child(a), deal + [card(game, a)], board, rounds, chance * p)
                else:
                    go(state.child(a), deal, card(game, a), rounds + [[]], chance * p)
            return
        seat = state.current_player()
        bet = any(step[1] == "bet" for step in rounds[0])
        names = {a: act(game, state, a, bet) for a in state.legal_actions()}
        legal = sorted(names.values())
        key = {"seat": seat + 1, "own": deal[seat]}
        key |= {"actions": [step[1] for step in rounds[0]]} if game == "kuhn3" else {"board": board, "rounds": [[s[1] for s in r] for r in rounds]}
        name = json.dumps(key, sort_keys=True)
        assert infosets.setdefault(state.information_state_string(seat), (name, names)) == (name, names), name
        for a in state.legal_actions():
            step = [seat + 1, names[a], legal]
            go(state.child(a), deal, board, rounds[:-1] + [rounds[-1] + [step]], chance)

    go(g.new_initial_state(), [], None, [[]], 1.0)
    keys = [name for name, _ in infosets.values()]
    assert len(set(keys)) == len(keys), "two OpenSpiel information states map to one of ours"
    return histories, infosets


def last_action(g):
    p = policies.TabularPolicy(g)
    for s, row in zip(p.states, p.action_probability_array):
        row[:] = 0
        row[s.legal_actions()[-1]] = 1
    return p


def measure(g, p):
    out = {"nash_conv": exploitability.nash_conv(g, p)}
    if g.num_players() == 2:
        out["exploitability"] = exploitability.exploitability(g, p)
    return out


def by_key(infosets, table):
    """{OpenSpiel information state: {action number: value}} as [our key, {our action: value}] rows, sorted by key."""
    rows = [[json.loads(name), {names[a]: float(v) for a, v in sorted(table[s].items()) if a in names}] for s, (name, names) in infosets.items()]
    return sorted(rows, key=lambda row: json.dumps(row[0], sort_keys=True))


def cfr_plus(g, infosets, steps, full):
    """CFR+ exactly as OpenSpiel runs it (conventions: seven steps), measured at the given iterations."""
    solver, out = cfr.CFRPlusSolver(g), []
    for t in range(1, max(steps) + 1):
        solver.evaluate_and_update_policy()
        if t in steps:
            average = solver.average_policy()
            entry = {"iteration": t} | measure(g, average)
            if t in full:
                entry["average_policy"] = by_key(infosets, {s: dict(enumerate(average.policy_for_key(s))) for s in infosets})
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
        "limits": LIMITS, "explained": [], "games": {}}
    for game, spec in GAMES.items():
        g = pyspiel.load_game(spec)
        histories, infosets = walk(game, g)
        fixed = {"uniform": policies.UniformRandomPolicy(g), "first_action": policies.FirstActionPolicy(g), "last_action": last_action(g)}
        entry = {"parameters": g.get_parameters(), "histories": sorted(histories, key=lambda h: json.dumps(h, sort_keys=True)),
                 "information_sets": sorted([json.loads(n) | {"legal": sorted(names.values())} for n, names in infosets.values()], key=lambda k: json.dumps(k, sort_keys=True)),
                 "policies": {name: measure(g, p) for name, p in fixed.items()}}
        if game == "kuhn":
            optimal = policies.pyspiel_policy_to_python_policy(g, pyspiel.kuhn_poker.get_optimal_policy(0.2))
            entry["equilibrium_alpha_0.2"] = {"value_seat_1": expected_game_score.policy_value(g.new_initial_state(), [optimal] * 2)[0]} | measure(g, optimal)
        steps = {"kuhn": [1, 2, 3, 10, 100], "leduc": [1, 2, 3, 10, 100, 1000], "kuhn3": [1, 10, 100]}[game]
        entry["cfr_plus"] = cfr_plus(g, infosets, steps, {1, 10, 100})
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
