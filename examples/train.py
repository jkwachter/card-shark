"""Train a learner of your own until it is good enough, interrupt and resume a run, and solve by sampling.

    python examples/train.py

Read examples/README.md first: it says how to install cardshark and what to expect.
"""

import signal
import tempfile

import numpy as np

import cardshark
from cardshark import (ExploitabilityAtMost, LinearPolicy, StepLimit, TabularPolicy, TimeLimit, Trainer, exploitability,
                       make, solve)

TABLES, STEPS = 256, 16  # a learner learns from 16 steps at each of 256 tables at a time


class Reinforce:
    """REINFORCE with an entropy bonus: actions that won become more likely, and none dies out too early.

    Plain REINFORCE, without the bonus, does not solve Kuhn: 0 of 10 runs reached an exploitability of
    0.05 in 6,000,000 steps, with it 10 of 10. See examples/README.md for what was measured."""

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


def learn(limit, updates_per_look, minutes):
    enough = ExploitabilityAtMost(limit)
    rule = enough | TimeLimit(minutes=minutes)
    print("\nA learner written in this script (class Reinforce) plays Kuhn poker against itself.\n"
          "A step is one decision at one table. A look measures the present policy, every "
          f"{TABLES * STEPS * updates_per_look:,} steps.\n"
          "Look 0 is before training, when every legal move is equally likely.\n"
          f"Training stops at the first look that meets the rule:\n  {rule}")
    learner = Reinforce(longest=3)  # the most decisions in one game: 3 in Kuhn, but 8 in Leduc
    trainer = Trainer(learner, "kuhn", seed=1, num_envs=TABLES, steps_per_env=STEPS, updates_per_look=updates_per_look,
                      stop=rule, on_evaluate=lambda look: print(f"  {look}"))
    result = trainer.run()
    print("  stopped by:", *result.stopped_by)
    if enough in result.stopped_by:
        print("  This look met the limit. Trained further, it can rise above the limit again.")
    else:
        print("  The time ran out before a look met the limit.")


def press_ctrl_c(look):
    if look.number == 3:
        signal.raise_signal(signal.SIGINT)


def interrupt(updates_per_look):
    print("\nInterrupt and resume: the same training twice, once without a pause, once stopped by Ctrl-C.")
    settings = {"seed": 1, "num_envs": TABLES, "steps_per_env": STEPS, "updates_per_look": updates_per_look,
                "stop": StepLimit(4 * TABLES * STEPS * updates_per_look)}  # four looks after the one at the start
    whole = Trainer(Reinforce(longest=3), "kuhn", **settings).run()
    with tempfile.TemporaryDirectory() as folder:
        stopped = Trainer(Reinforce(longest=3), "kuhn", checkpoint_dir=folder, on_evaluate=press_ctrl_c, **settings)
        try:
            stopped.run()
        except KeyboardInterrupt:
            resumed = Trainer.resume(folder, Reinforce(longest=3)).run()
    pause = f" (Ctrl-C at {stopped.looks[-1].steps:,} steps)"
    for name, result, more in ("no pause:", whole, ""), ("resumed: ", resumed, pause):
        value = exploitability(TabularPolicy.from_policy(make("kuhn").spec, result.policy)).value
        print(f"  {name} {result.looks[-1].steps:,} steps, exploitability {value:.6g} chips per game{more}")
    looks = "equal" if resumed.looks == whole.looks else "NOT equal"  # their times are not compared
    same = resumed.policy.weights.tobytes() == whole.policy.weights.tobytes()
    print(f"  All looks are {looks}, times apart. All weights are", "equal, bit for bit." if same else "NOT equal.")
    print("  This holds because this learner repeats itself exactly, on the same machine and operating\n"
          "  system, with the same NumPy and number of threads.")


def sample(iterations):
    print(f"\nThe sampling solver ES-MCCFR on Kuhn poker, {iterations:,} iterations,\n"
          "twice with seed 7, to show that a run can be repeated exactly:")
    first, second = (solve("kuhn", algorithm="es-mccfr", iterations=iterations, seed=7) for _ in range(2))
    for number, solution in enumerate((first, second), 1):
        print(f"  run {number}: exploitability {solution.exploitability.value!r} chips per game")
    same = first.average_policy.probs.tobytes() == second.average_policy.probs.tobytes()
    print("  All probabilities of the two policies are", "equal, bit for bit." if same else "NOT equal.")


def main(limit=0.05, updates_per_look=25, iterations=100_000, minutes=10):
    print(f"cardshark {cardshark.__version__}: training.\n"
          "Exploitability is what an opponent who knows the policy and plays best against it wins per\n"
          "game, in chips, averaged over both seats. Lower is better; 0 is an equilibrium.")
    learn(limit, updates_per_look, minutes)
    interrupt(updates_per_look)
    sample(iterations)


if __name__ == "__main__":
    main()
