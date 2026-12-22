"""Any policy as a table: asked at every information state, measured, played, and refused."""

import numpy as np
import pytest

from cardshark import LinearPolicy, Policy, TabularPolicy, exploitability, make_vec, solve, solver

THREE = {"players": 3, "ranks": 4}
KUHN, LEDUC = make_vec("kuhn", 1).spec, make_vec("leduc", 1).spec


class Uniform(Policy):
    def probabilities(self, observation, action_mask):
        return action_mask / action_mask.sum(axis=1, keepdims=True)


def linear(spec, dtype=np.float64):
    size = spec.observation_spec.shape[0], spec.action_spec.num_actions
    return LinearPolicy(np.random.default_rng(6).normal(size=size).astype(dtype))


def test_uniform_play_has_the_known_exploitability():
    assert exploitability(TabularPolicy.from_policy(KUHN, Uniform())).value == pytest.approx(11 / 24, abs=1e-15)
    leduc = exploitability(TabularPolicy.from_policy(LEDUC, Uniform())).value
    assert leduc == np.uint64(0x4002_fd27_d27d_27d2).view(np.float64)  # as in tests/all/python_face.rs


def test_a_table_as_a_policy_and_back_is_the_same_table():
    table = solve("leduc", "cfr+", iterations=50).average_policy
    again = TabularPolicy.from_policy(LEDUC, table)
    assert again.keys == table.keys and np.array_equal(again.probs, table.probs)


# Leduc: what 32 steps meet. All 936 states wait for python/close.
@pytest.mark.parametrize("game, variant, states", [("kuhn", None, 12), ("kuhn", THREE, 48), ("leduc", None, 833)])
def test_each_row_belongs_to_the_state_that_the_environment_shows(game, variant, states):
    """The policy sees the environment's observations here, and those of `from_policy` there."""
    env, rng, met = make_vec(game, 512, variant, seed=3), np.random.default_rng(4), set()
    policy, step = linear(env.spec), env.reset()
    table = TabularPolicy.from_policy(env.spec, policy)
    while len(met) < states:
        rows = [table.row(key) for key in step.info_state_key]
        assert np.allclose(policy.probabilities(step.observation, step.action_mask), table.probs[rows], 0, 1e-12)
        assert np.array_equal(table.probabilities(step.observation, step.action_mask), table.probs[rows])
        met.update(rows)
        step = env.step((rng.random(step.action_mask.shape) * step.action_mask).argmax(axis=1))
    actions, _ = table.act(step.observation, step.action_mask, rng=rng)
    assert step.action_mask[range(512), actions].all()


class Batchwise(Policy):
    """Takes the mean over all rows from some, as a layer that normalises over the batch does. Writes to
    its arrays, and answers in the same one each time."""

    def __init__(self, rows=slice(None)):
        self.rows, self.answer = rows, np.empty((12, 5))

    def probabilities(self, observation, action_mask):
        observation[self.rows] -= 0.01 * observation.mean(axis=0)
        self.answer[:] = linear(KUHN).probabilities(observation, action_mask)
        observation[...], action_mask[...] = 0, True
        return self.answer


class Placed(Uniform):
    """Plays differently in the first place of a batch of at most `most` rows; with 1, only as in a lobby."""

    def __init__(self, most):
        self.most = most

    def probabilities(self, observation, action_mask):
        if len(action_mask) <= self.most:
            action_mask[0] &= action_mask[0].cumsum() == 1
        return super().probabilities(observation, action_mask)


class Dropout(Policy):
    chance = np.random.default_rng(1)

    def probabilities(self, observation, action_mask):
        return linear(KUHN).probabilities(observation * (self.chance.random(observation.shape) > 0.1), action_mask)


@pytest.mark.parametrize("policy", [Batchwise(), Batchwise(-1), Batchwise(-2), Placed(1), Placed(12), Dropout()])
def test_a_policy_whose_rows_depend_on_each_other_or_on_chance_is_refused(policy):
    with pytest.raises(ValueError, match=r"^probabilities of row \d+ changed when other rows changed. Each answer may "
                       "depend on its own row only, not on other rows or on chance. A network must be in evaluation "
                       "mode$"):
        TabularPolicy.from_policy(KUHN, policy)


class Rounded(Policy):
    """Moves by 6e-5 when it is asked for one row, as an honest network of float32 may."""

    def probabilities(self, observation, action_mask):
        return linear(KUHN).probabilities(observation - 1e-4 * (len(observation) == 1), action_mask)


def test_a_network_may_round_otherwise_for_one_row():
    assert np.array_equal(TabularPolicy.from_policy(KUHN, Rounded()).probs, TabularPolicy.from_policy(KUHN, linear(KUHN)).probs)


def test_rows_of_float32_are_divided_by_their_sums():
    table = TabularPolicy.from_policy(LEDUC, linear(LEDUC, np.float32))
    assert np.abs(table.probs.sum(axis=1) - 1).max() < 1e-15


class Own(Uniform):
    def act(self, observation, action_mask, state=None, *, rng):
        return action_mask.argmax(axis=1), None


class Fixed(Policy):
    def __init__(self, change, **named):
        self.change = change
        vars(self).update(named)

    def probabilities(self, observation, action_mask):
        return self.change(action_mask / action_mask.sum(axis=1, keepdims=True))


class Bold(TabularPolicy):
    """A solved table to which somebody added exploration."""

    def probabilities(self, observation, action_mask):
        return 0.9 * super().probabilities(observation, action_mask) + 0.1 * Uniform().probabilities(observation, action_mask)


def table(kind=TabularPolicy, **named):
    uniform = TabularPolicy.uniform("kuhn")
    made = kind(KUHN, uniform.keys, uniform.probs)
    vars(made).update(named)
    return made


OWN = (" has an act of its own, so it may play differently from its probabilities, which is what exploitability "
       "measures. Remove act, or use StepLimit or TimeLimit")


@pytest.mark.parametrize("call, text", [
    (lambda: TabularPolicy.from_policy(KUHN, "random"), "str is not a cardshark.Policy, which exploitability needs. "
     "Derive it from Policy and write probabilities"),
    (lambda: TabularPolicy.from_policy(KUHN, Fixed(None, stateful=True)), "Fixed says stateful = True, but agents with "
     "memory are planned and not available yet. Leave it out and decide from the observation alone"),
    (lambda: TabularPolicy.from_policy(KUHN, Own()), "Own" + OWN),
    (lambda: TabularPolicy.from_policy(KUHN, Fixed(None, act=Own().act)), "Fixed" + OWN),
    (lambda: TabularPolicy.from_policy(KUHN, Fixed(None, act=Uniform().act)), "Fixed" + OWN),
    (lambda: exploitability(table(act=Uniform().act)), "TabularPolicy" + OWN),
    (lambda: exploitability(table(Bold)), "Bold has probabilities of its own, so it does not play the rows it stores. "
     "Make a table of what it plays with TabularPolicy.from_policy(spec, policy)"),
    (lambda: TabularPolicy.from_policy("kuhn", Uniform()), "spec is 'kuhn', but must be a GameSpec, such as env.spec "
     "or policy.spec"),
    (lambda: TabularPolicy.from_policy(KUHN, Fixed(lambda rows: rows[:1])), "probabilities has shape (1, 5), but must "
     "have shape (12, 5): one row for each decision and one column for each action"),
    (lambda: TabularPolicy.from_policy(KUHN, Fixed(lambda rows: np.full_like(rows, 0.2))), "probabilities[0, 0] is "
     "0.2, but must be 0: fold is not legal there. Set illegal actions to 0, then divide by the sum"),
    (lambda: exploitability(Uniform()), "policy is a Uniform, but must be a TabularPolicy. Make one with "
     "TabularPolicy.from_policy(spec, policy)"),
    (lambda: TabularPolicy.uniform("kuhn").probabilities(np.full((2, 25), 0.5, np.float32), None), "observation[0] "
     "belongs to no information state of kuhn. Pass it as the environment gave it: float32, not scaled"),
])
def test_each_refusal_says_what_is_wrong(call, text):
    with pytest.raises(ValueError) as refused:
        call()
    assert str(refused.value) == text


def test_two_states_with_one_observation_are_refused_at_the_lookup_only(monkeypatch):
    situations, seen = solver._situations("kuhn", tuple(KUHN.variant.items()))
    monkeypatch.setattr(solver, "_situations", lambda *_: (situations, seen[[0, *range(11)]]))
    solver._by_observation.cache_clear()
    table = TabularPolicy.from_policy(KUHN, Uniform())
    assert table.row(table.keys[1]) == 1 and exploitability(table).value == pytest.approx(11 / 24)
    with pytest.raises(ValueError, match="^two information states of kuhn have the same observation, so this table "
                       r"cannot be looked up by observation. Use row\(key\)$"):
        table.probabilities(seen, None)
