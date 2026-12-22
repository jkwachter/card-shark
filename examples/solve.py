"""How good is a policy? Exact solving and exact best response in small poker games.

    python examples/solve.py

Run it in a copy of the repository: it reads two files of the repository. Read
examples/README.md first: it says how to install cardshark and what to expect.
"""

import hashlib
import json
import platform
import time
from fractions import Fraction
from pathlib import Path

import numpy as np

import cardshark
from cardshark import TabularPolicy, best_response, exploitability, nash_conv, solve

TOP = Path(__file__).resolve().parents[1]
# OpenSpiel's figures, computed once with OpenSpiel 2.0.2 and committed; OpenSpiel is not needed here.
OPENSPIEL = TOP / "crates/cardshark-algos/tests/data/openspiel-2.0.2.json"
# The equilibrium that Szafron, Gibson and Sturtevant published in 2013, as the game's tests hold it.
SZAFRON = TOP / "crates/cardshark-games/tests/conformance/data/kuhn3_values.jsonl"
THREE = {"players": 3, "ranks": 4}
LETTERS = {"check": "K", "bet": "B", "fold": "F", "call": "C"}  # as Szafron et al. write the actions


def read(path, what):
    """The file's bytes, or None with a plain sentence when it is not there."""
    if not path.is_file():
        print(f"  {what} is not shown, because this file is missing:\n  {path.relative_to(TOP).as_posix()}\n"
              "  It is part of the repository: run this script in a complete copy of it.")
        return None
    return path.read_bytes()


def kuhn(iterations):
    print("\nExploitability: what an opponent who knows the policy and answers it as well\n"
          "as possible wins per game, averaged over both seats; 0 at an equilibrium.")
    print(f"\nKuhn poker, two players; the first player is seat 0. {iterations:,} iterations:")
    print("  solver  value of seat 0     distance from -1/18  exploitability")
    for algorithm in ("cfr+", "dcfr", "pcfr+"):
        solution = solve("kuhn", algorithm, iterations=iterations)
        value = solution.values[0].value
        print(f"  {algorithm:<6}  {value:.15f}  {abs(value + 1 / 18):<19.1e}  {solution.exploitability.value:.1e}")
    print("  Every equilibrium of Kuhn poker is worth -1/18 to seat 0. PCFR+'s policy:")
    policy, names = solution.average_policy, solution.average_policy.spec.action_spec.names
    width = max(len(str(policy.situation(i))) for i in range(len(policy)))
    for i in range(len(policy)):
        chosen = ", ".join(f"{names[a]} {policy.probs[i, a]:.3f}" for a in np.flatnonzero(policy.legal[i]))
        print(f"    {str(policy.situation(i)):<{width}} -> {chosen}")
    print("  With J, seat 0 bets at some rate from 0 to 1/3; equilibria differ in it.")


def uniform(reference):
    print("\nUniform random play, measured by each seat's exact best response:")
    for game in ("kuhn", "leduc"):
        policy = TabularPolicy.uniform(game)
        gains = [best_response(policy, seat).gain.value for seat in (0, 1)]
        theirs = "" if reference is None else (f"; OpenSpiel: "
                                               f"{reference['games'][game]['policies']['uniform']['exploitability']}")
        print(f"  {game}: seat 0 gains {gains[0]:.6f}, seat 1 gains {gains[1]:.6f}")
        print(f"    exploitability, their mean: {exploitability(policy).value:.12g}{theirs}")
    print("  In Kuhn it is 11/24. Ours are shown to the 12 digits that OpenSpiel's file keeps.")


def leduc(target):
    print(f"\nLeduc poker: CFR+ until the exploitability is at most {target}:")
    start = time.perf_counter()
    solution = solve("leduc", "cfr+", iterations=100_000, target=target)
    seconds = time.perf_counter() - start
    print(f"  after {solution.iterations:,} iterations: exploitability {solution.exploitability.value:.6f}, "
          f"seat 0's value {solution.values[0].value:.6f}")
    print(f"  {seconds:.2f} s (rough, one {platform.system()} computer, not a measurement)")


def three_players(published):
    print("\nKuhn poker with three players and four cards (Szafron et al. 2013):")
    policy = TabularPolicy.uniform("kuhn", THREE)
    print(f"  uniform random play: NashConv {nash_conv(policy).value:.12g} (33/16)")
    if published is None:
        return
    line = json.loads(published.decode("utf-8").splitlines()[0])  # the line of the equilibrium
    rows = {}
    for i, key in enumerate(policy.keys):
        situation = policy.situation(i)
        seat, seen = str(situation.seat + 1), "".join(LETTERS[word] for _, word in situation.actions)
        p = Fraction(line["bet_or_call"][seat][situation.own[0]][line["situations"][seat].index(seen)])
        no, yes = ("fold", "call") if policy.legal[i, 0] else ("check", "bet")
        rows[key] = [float(p) if name == yes else float(1 - p) if name == no else 0.0
                     for name in policy.spec.action_spec.names]
    published = TabularPolicy.from_mapping(policy.spec, rows)
    values = [f"{best_response(published, seat).policy_value.value:.6f}" for seat in range(3)]
    print(f"  the published equilibrium: NashConv {nash_conv(published).value:.1e}, which is 0 within\n"
          "  1e-12, the rounding of floating point: no seat gains by deviating.")
    print(f"  values for seats 0, 1, 2: {', '.join(values)}\n  published: {', '.join(line['payoffs'])}")


def main(iterations=30_000, target=1e-3):
    print(f"cardshark {cardshark.__version__}: how good is a policy? All figures in chips per game.")
    found = read(OPENSPIEL, "OpenSpiel's figure")
    reference = None if found is None else json.loads(found)
    if reference is not None:
        print(f"OpenSpiel's figures: {reference['source']['release']}, from\n"
              f"  {OPENSPIEL.relative_to(TOP).as_posix()}\n  sha256 {hashlib.sha256(found).hexdigest()}")
    kuhn(iterations)
    uniform(reference)
    leduc(target)
    three_players(read(SZAFRON, "The published equilibrium"))


if __name__ == "__main__":
    main()
