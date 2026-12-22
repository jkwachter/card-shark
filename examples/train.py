"""Train a learner of your own until it is good enough, and solve by sampling.

    python examples/train.py

Read examples/README.md first: it says how to install cardshark and what to expect.
"""

import numpy as np

import cardshark
from cardshark import ExploitabilityAtMost, LinearPolicy, TimeLimit, Trainer, solve


class Reinforce:
    """REINFORCE with an entropy bonus: actions that won become more likely, and none dies out too early."""

    def __init__(self, longest, rate=1.0, entropy=0.1):  # longest: the most decisions in one game
        self.longest, self.rate, self.entropy = longest, rate, entropy

    def on_start(self, context):
        if context.steps_per_env < self.longest:
            raise ValueError(f"steps_per_env is {context.steps_per_env}, but Reinforce needs at least {self.longest}: "
                             "the most decisions in one game. Give the Trainer more, such as steps_per_env=16")
        spec = context.spec
        self.weights = np.zeros((spec.observation_spec.shape[0], spec.action_spec.num_actions))

    def observe(self, batch):
        self.batch = batch

    def update(self):
        b, use = self.batch, self.batch.finished.copy()
        use[len(use) - self.longest + 1:] = False  # of these rows, only some are finished: a bias
        seen, action, rows = b.observation[use], b.action[use], np.arange(use.sum())
        chances = self.policy().probabilities(seen, b.action_mask[use])
        won = b.returns[use] - self.entropy * np.log(chances[rows, action])
        errors = np.eye(chances.shape[1])[action] - chances
        self.weights = self.weights + self.rate * seen.T @ (errors * won[:, None]) / len(rows)
        return {"mean_return": won.mean()}

    def policy(self):
        return LinearPolicy(self.weights)

    def state_dict(self):
        return {"weights": self.weights, "longest": self.longest, "rate": self.rate, "entropy": self.entropy}

    def load_state_dict(self, state):
        vars(self).update(state)


def learn(limit, updates_per_look):
    rule = ExploitabilityAtMost(limit) | TimeLimit(minutes=10)
    print("\nA learner of your own plays Kuhn poker against itself. It is measured at each look,\n"
          f"and stops at the first look that meets the rule:\n  {rule}")
    learner = Reinforce(longest=3)  # the most decisions in one game: 3 in Kuhn, but 8 in Leduc
    trainer = Trainer(learner, "kuhn", seed=1, num_envs=256, steps_per_env=16, updates_per_look=updates_per_look,
                      stop=rule, on_evaluate=lambda look: print(f"  {look}"))
    result = trainer.run()
    print("  stopped by:", *result.stopped_by)
    print("  This does not mean that it has settled: trained further, it can rise above the limit again.")


def sample(iterations):
    print(f"\nThe sampling solver ES-MCCFR on Kuhn poker, {iterations:,} iterations, twice with seed 7:")
    first, second = (solve("kuhn", algorithm="es-mccfr", iterations=iterations, seed=7) for _ in range(2))
    for solution in (first, second):
        print(f"  exploitability {solution.exploitability.value!r}")
    same = first.average_policy.probs.tobytes() == second.average_policy.probs.tobytes()
    print("  All probabilities of the two policies are", "equal, bit for bit." if same else "NOT equal.")


def main(limit=0.05, updates_per_look=25, iterations=100_000):
    print(f"cardshark {cardshark.__version__}: training. Exploitability is in chips per game, 0 at an equilibrium.")
    learn(limit, updates_per_look)
    sample(iterations)


if __name__ == "__main__":
    main()
