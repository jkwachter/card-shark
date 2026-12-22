# cardshark

Card games from Python, for research on games with hidden cards.

**This is a start.** There is no release, no trained model, no way to export one, and no way to play against people yet. Names may still change.

## What works today

- **Games:** Kuhn poker for two or three players, Leduc hold'em for two.
- **One table or many at once:** `make` sets up one, `make_vec` hundreds side by side, with NumPy arrays.
- **Repeatable:** the same seed deals the same cards.
- **Solving these small games, with two players:** `solve` approaches an equilibrium with CFR+, DCFR, PCFR+ or HS-DCFR(30), which walk the whole game, or with ES-MCCFR, which samples it. `help(cardshark.solve)` says where our HS-DCFR(30) departs from its paper. `exploitability`, computed exactly over the whole game, says what an opponent who knows a policy and answers it as well as possible wins per game, averaged over both seats. `TabularPolicy.from_policy` turns a `Policy` you wrote into a table, so that it is measured the same way.
- **Training your own method:** you write a learner, a class with five methods. `Trainer` lets its policy play in every seat, measures it at regular looks, and stops at the first look that meets your rule: a number of steps, a time, or, with two players, an exact exploitability, joined with `|` (or) and `&` (and). Batches come as NumPy arrays and the policy answers with NumPy arrays; in between, a learner may use PyTorch (tried with version 2.0.1 on the CPU), and for a checkpoint it turns its tensors into arrays. [examples/](examples/) shows a complete learner, and the solvers.
- **Going on after an interruption:** with a `checkpoint_dir`, a run saves itself at each look, and `Trainer.resume` goes on from there. It ends bit for bit like an uninterrupted run on the same machine and operating system, with the same NumPy and the same number of threads, if the learner's update is deterministic and no time limit stops it.
- **Systems:** x86-64 with Python 3.11 to 3.15. The build in a Linux container is the official one; Windows 11 is tested too. Nobody has tried macOS.

## Build and install

You build the install file yourself. [BUILDING.md](BUILDING.md) says what you need. Then, in the top folder of this repository:

- **Windows,** with Docker: `python ci/wheel.py` makes the file for Linux in the container, then the one for Windows. `--native` makes only the one for Windows, without Docker.
- **Linux,** with Docker: `python ci/container.py python ci/wheel.py --inside`

The files land in `dist/`: `win_amd64` in the name is for Windows, `manylinux` for Linux. Install yours, best into a virtual environment, with `python -m pip install dist/` and its name. pip also installs NumPy.

## Play one hand of Kuhn poker with random moves

```python
import random
import cardshark

env = cardshark.make("kuhn", seed=7)
step = env.reset()
while not step.terminated:
    word, action = random.choice(list(step.info["legal_actions"].items()))
    print("Seat", step.current_player, "plays", word)
    step = env.step(action)
print("Chips won or lost by each seat:", step.rewards)
```

`help(cardshark.make)`, `help(cardshark.VecStep)`, `help(cardshark.solve)`, `help(cardshark.Learner)` and `help(cardshark.Trainer)` explain the rest. **Planned:** ready-made deep learners, export of trained models, more games, and a lobby to play against models. Licence: [Apache-2.0](LICENSE).
