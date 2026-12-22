"""Policies: what they draw, and what is refused."""

import numpy as np
import pytest

from cardshark import LinearPolicy, Policy
from cardshark.agents.policy import check_probabilities

LEGAL = np.array([[False, True, True, True], [True, True, False, False], [False, True, False, False]])
SEEN = np.random.default_rng(3).normal(size=(3, 5)).astype(np.float32)


class Fixed(Policy):
    def __init__(self, rows):
        self.rows = rows

    def probabilities(self, observation, action_mask):
        return self.rows


def test_act_draws_by_the_rule_that_never_changes():
    rows = np.array([[0, 0.25, 0.25, 0.5], [0.1, 0.9, 0, 0], [0, 1, 0, 0]], np.float32)
    policy, rng, again, drawn = Fixed(rows), np.random.default_rng(5), np.random.default_rng(5), []
    for _ in range(300):
        actions, state = policy.act(SEEN, LEGAL, rng=rng)
        numbers = again.random(3)
        for row, number, action in zip(rows, numbers, actions, strict=True):
            sums = [sum(float(p) for p in row[:a + 1]) for a in range(4)]
            assert action == next(a for a in range(4) if sums[a] > number * sums[-1])
        assert state is None and LEGAL[range(3), actions].all()
        drawn.append(actions)
    assert np.mean(np.array(drawn)[:, 0] == 3) == pytest.approx(0.5, abs=0.1)


@pytest.mark.parametrize("number, expected", [(0.0, [1, 0, 1]), (np.nextafter(1, 0), [2, 1, 1])])
def test_the_smallest_and_the_largest_number_also_draw_an_action_with_a_chance(number, expected):
    class Drawn:
        def random(self, size):
            return np.full(size, number)

    rows = np.array([[0, 0.5, 0.49999, 0], [0.1, 0.89999, 0, 0], [0, 0.99999, 0, 0]], np.float32)  # just below 1
    assert Fixed(rows).act(SEEN, LEGAL, rng=Drawn())[0].tolist() == expected


@pytest.mark.parametrize("dtype", [np.float32, np.float64])
def test_a_linear_policy_is_a_softmax_over_the_legal_actions(dtype):
    weights = np.random.default_rng(4).normal(size=(5, 4)).astype(dtype)
    policy, before = LinearPolicy(weights), weights.copy()
    weights[:] = 0  # the policy keeps its own
    probs = policy.probabilities(SEEN, LEGAL)
    for row, seen, legal in zip(probs, SEEN, LEGAL, strict=True):
        powers = [np.exp(float(seen @ before[:, a])) if legal[a] else 0 for a in range(4)]
        assert row == pytest.approx(np.array(powers) / sum(powers), rel=1e-5)
    check_probabilities(probs, LEGAL)
    with pytest.raises(ValueError, match="read-only"):
        policy.weights[0] = 1


GOOD = np.array([[0, 0.5, 0.5, 0], [1, 0, 0, 0], [0, 1, 0, 0]])


def but(i, a, value):
    rows = GOOD.copy()
    rows[i, a] = value
    return rows


@pytest.mark.parametrize("rows, text", [
    (GOOD[:, :3], "probabilities has shape (3, 3), but must have shape (3, 4): one row for each decision and one "
     "column for each action"),
    (but(0, 1, np.nan), "probabilities[0, 1] is nan, but must be a number from 0 to 1"),
    (but(1, 0, -0.5), "probabilities[1, 0] is -0.5, but must be a number from 0 to 1"),
    (but(0, 0, 0.2), "probabilities[0, 0] is 0.2, but must be 0: action 0 is not legal there. Set illegal actions to 0, "
     "then divide by the sum"),
    (but(0, 1, 0.4), "probabilities[0] adds up to 0.9, but must add up to 1 within 1e-9"),
    (but(0, 1, 0.501).astype(np.float32), "probabilities[0] adds up to 1.0009999871253967, but must add up to 1 within 5e-5"),
    (GOOD.astype(bool), "probabilities have the type bool, but must be numbers"),
])
def test_what_is_no_policy_is_refused(rows, text):
    with pytest.raises(ValueError) as refused:
        Fixed(rows).act(SEEN, LEGAL, rng=np.random.default_rng(0))
    assert str(refused.value) == text


def test_the_word_for_an_action_and_the_shape_of_weights():
    with pytest.raises(ValueError, match="is 0.2, but must be 0: fold is not legal there"):
        check_probabilities(but(0, 0, 0.2), LEGAL, ("fold", "check", "call", "bet"))
    with pytest.raises(ValueError, match=r"^weights has shape \(4,\) and type float64, but must be a table of numbers"):
        LinearPolicy(np.zeros(4))
