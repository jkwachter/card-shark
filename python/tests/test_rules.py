"""Stopping rules: each fires exactly at the first look that satisfies it (TS-9), and nothing is dropped."""

import json
import random
from types import SimpleNamespace

import numpy as np
import pytest

from cardshark import AllOf, AnyOf, ExploitabilityAtMost, Plateau, StepLimit, TimeLimit, WinRateAtLeast, make
from cardshark.train.rules import checked_rule, rule_from_dict

LOW, STEPS, TIME = ExploitabilityAtMost(0.3), StepLimit(300), TimeLimit(seconds=30)


def run(values, seconds=None):
    """A scripted run with a scripted clock: 100 steps and, unless given, 10 seconds between two looks."""
    return [SimpleNamespace(number=k, steps=100 * k, seconds=10.0 * k if seconds is None else seconds[k],
                            figures={} if value is None else {"exploitability": value})
            for k, value in enumerate(values)]


def fires(rule, looks):
    """The number of the first look at which the rule is met, and the simple rules that met it."""
    return next(((k, met) for k in range(len(looks)) if (met := rule.met(looks[:k + 1]))), None)


@pytest.mark.parametrize("rule, expected", [
    (StepLimit(1), 1), (StepLimit(300), 3), (StepLimit(301), 4), (StepLimit(501), None),
    (TimeLimit(seconds=30), 3), (TimeLimit(seconds=30.01), 4), (TimeLimit(minutes=1), None),
    (ExploitabilityAtMost(0.9), 0), (ExploitabilityAtMost(0.3), 3), (ExploitabilityAtMost(0.29), None),
])
def test_each_rule_fires_at_the_first_look_that_meets_it(rule, expected):
    # Look 0 comes before training. At look 3 the figure equals the limit; at look 4 it is above it again.
    found = fires(rule, run([0.9, 0.6, 0.31, 0.3, 0.4, 0.5]))
    assert found == (None if expected is None else (expected, (rule,)))


def test_time_counts_from_the_start_and_not_from_look_0():
    # Measuring look 0 takes time too. Counted from there, the limit would be met one look later.
    assert fires(TIME, run([None] * 4, [5.0, 20.0, 30.0, 40.0])) == (2, (TIME,))


def test_joined_rules_agree_with_python_on_scripted_runs():
    """a & b | c and (a | b) & c for every order of the parts, against `and` and `or` on their answers."""
    draw, orders = random.Random(4), [(0, 1, 2), (0, 2, 1), (1, 0, 2), (1, 2, 0), (2, 0, 1), (2, 1, 0)]
    parts = LOW, STEPS, TIME
    for _ in range(60):
        clock = sorted(draw.choices(range(50), k=6))
        looks = run([draw.choice([0.2, 0.3, 0.5, 0.6]) for _ in range(6)], clock)
        for k in range(6):
            met = [bool(part.met(looks[:k + 1])) for part in parts]
            for i, j, m in orders:
                a, b, c = parts[i], parts[j], parts[m]
                assert bool((a & b | c).met(looks[:k + 1])) == (met[i] and met[j] or met[m])
                assert bool(((a | b) & c).met(looks[:k + 1])) == ((met[i] or met[j]) and met[m])


def test_all_parts_must_be_met_at_the_same_look():
    assert fires(LOW & STEPS, run([0.9, 0.2, 0.9, 0.9, 0.3])) == (4, (LOW, STEPS))


def test_a_rule_names_every_part_that_met_it_once():
    looks = run([0.9, 0.9, 0.9, 0.3])
    assert fires(LOW | TIME | StepLimit(1000), looks) == (3, (LOW, TIME))
    assert fires(LOW & TIME | StepLimit(1000) | LOW & STEPS, looks) == (3, (LOW, TIME, STEPS))


def test_a_look_without_the_figure_does_not_meet_the_rule():
    """The run went on under another rule: the last look measured nothing, the next one does."""
    assert fires(LOW, run([None, None, 0.2])) == (2, (LOW,))
    assert fires(LOW | STEPS, run([None] * 5)) == (3, (STEPS,))


@pytest.mark.parametrize("rule", [LOW, STEPS | LOW, StepLimit(1000) & LOW])
def test_a_figure_that_is_no_number_is_an_error_and_never_a_no(rule):
    # Also where another part has already decided: at look 3, 300 steps are reached and 1000 are not.
    with pytest.raises(ValueError, match="^exploitability is nan at look 3, so the stopping rule cannot be judged$"):
        rule.met(run([0.9, 0.9, 0.9, float("nan")]))


def test_a_rule_asks_for_its_figure_and_spends_no_error_on_an_exact_one():
    assert LOW.needs(0) == (LOW | TIME).needs(7) == (STEPS & (TIME | LOW)).needs(1) == {"exploitability": 0.0}
    assert STEPS.needs(0) == (STEPS | TIME).needs(3) == {}


@pytest.mark.parametrize("rule, limits", [
    (LOW, (None, None)), (STEPS, (300, None)), (TIME, (None, 30.0)),
    (LOW | STEPS | StepLimit(200) | TIME, (200, 30.0)), (LOW & STEPS, (None, None)), (STEPS & TIME, (None, None)),
    (STEPS & StepLimit(200), (300, None)), ((STEPS | TIME) & StepLimit(500), (500, None)),
])
def test_the_limits_say_when_a_rule_is_surely_met(rule, limits):
    assert rule.limits() == limits


def test_a_rule_survives_its_way_through_a_file():
    rule = ExploitabilityAtMost(0.05) & StepLimit(10**12) | TimeLimit(minutes=10)
    assert rule.to_dict() == {"any_of": [{"all_of": [{"exploitability_at_most": {"limit": 0.05}},
                                                     {"step_limit": {"steps": 10**12}}]},
                                         {"time_limit": {"seconds": 600.0}}]}
    again = rule_from_dict(json.loads(json.dumps(rule.to_dict())))
    assert again == rule and hash(again) == hash(rule) and again != ExploitabilityAtMost(0.05) | TimeLimit(minutes=10)
    assert str(rule) == "(exploitability at most 0.05 and 1,000,000,000,000 steps) or 600 s"
    with pytest.raises(ValueError, match='^this version of cardshark knows no stopping rule "plateau"$'):
        rule_from_dict({"any_of": [{"plateau": {"looks": 3}}]})


def test_rules_are_plain_data():
    assert LOW | (STEPS | TIME) == AnyOf([LOW, STEPS, TIME]) == (LOW | STEPS) | TIME
    assert LOW & STEPS & TIME == AllOf([LOW, STEPS, TIME]) != AnyOf([LOW, STEPS, TIME])
    assert TimeLimit(hours=1, minutes=1, seconds=0.5) == TimeLimit(seconds=3660.5)
    rule = StepLimit(np.int64(5)) | ExploitabilityAtMost(np.float32(0.5))  # JSON knows no NumPy
    assert json.dumps(rule.to_dict()) == '{"any_of": [{"step_limit": {"steps": 5}}, {"exploitability_at_most": {"limit": 0.5}}]}'
    with pytest.raises(AttributeError):
        LOW.limit = 1


@pytest.mark.parametrize("wrong", [lambda: LOW or STEPS, lambda: LOW and STEPS, lambda: not LOW, lambda: bool(LOW | TIME)])
def test_pythons_own_or_and_and_are_refused(wrong):
    with pytest.raises(TypeError) as caught:
        wrong()
    assert str(caught.value) == ('a stopping rule is neither true nor false. Write a | b for "or" and a & b for "and"; '
                                 'Python\'s own "or" and "and" would drop one of the two')


LIMIT, AT_LEAST = "but must be a number above 0, in chips per game", "but must be a whole number of at least 1"
RULE = "but must be a stopping rule, such as ExploitabilityAtMost(0.05) or StepLimit(1_000_000)"
TIME_ABOVE_0 = "TimeLimit needs a time above 0, such as TimeLimit(minutes=10)"
PLANNED = "is planned but not available yet. Use ExploitabilityAtMost, StepLimit or TimeLimit"


@pytest.mark.parametrize("make_rule, text", [
    *[(lambda value=value: ExploitabilityAtMost(value), f"limit is {value!r}, {LIMIT}")
      for value in (-1, 0, True, "0.05", float("nan"), float("inf"), 10**400)],
    *[(lambda value=value: StepLimit(value), f"steps is {value!r}, {AT_LEAST}") for value in (0, True, 1e6)],
    (lambda: TimeLimit(), TIME_ABOVE_0), (lambda: TimeLimit(minutes=0), TIME_ABOVE_0),
    (lambda: TimeLimit(minutes=5, seconds=-1), "seconds is -1, but must be a number of at least 0"),
    (lambda: AnyOf([]), "AnyOf needs at least one stopping rule"), (lambda: AllOf([]), "AllOf needs at least one stopping rule"),
    (lambda: AnyOf([LOW, 0.05]), f"rules[1] is 0.05, {RULE}"), (lambda: checked_rule("stop", 0.05), f"stop is 0.05, {RULE}"),
    (lambda: WinRateAtLeast(0.55, against="random"), f"WinRateAtLeast {PLANNED}"), (lambda: Plateau(looks=5), f"Plateau {PLANNED}"),
])
def test_the_words_of_every_refusal(make_rule, text):
    with pytest.raises(ValueError) as caught:
        make_rule()
    assert str(caught.value) == text


def test_a_game_without_exploitability_is_refused_before_it_is_played():
    three = make("kuhn", {"players": 3, "ranks": 4}).spec
    for rule in (LOW, STEPS & (TIME | LOW)):
        with pytest.raises(ValueError) as caught:
            rule.check(three)
        assert str(caught.value) == ('ExploitabilityAtMost needs a two-player zero-sum game, but kuhn with {"players": 3, '
                                     '"ranks": 4} has 3 seats. Use StepLimit or TimeLimit')
        rule.check(make("kuhn").spec)
    (STEPS | TIME).check(three)
