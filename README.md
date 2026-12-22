# cardshark

Card games from Python, for research on games with hidden cards.

**This is a start.** There is no release, no training program, no trained model and no way to play against people yet. Names may still change.

## What works today

- **Games:** Kuhn poker for two or three players, Leduc hold'em for two.
- **One table or many at once:** `make` sets up one, `make_vec` hundreds side by side, with NumPy arrays.
- **Repeatable:** the same seed deals the same cards.
- **Solving these small games:** `solve` approaches an equilibrium with CFR+, DCFR or PCFR+. `exploitability`, computed exactly over the whole game, says what an opponent who knows a policy and answers it as well as possible wins per game, averaged over both seats. [examples/](examples/) shows both.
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

`help(cardshark.make)`, `help(cardshark.VecStep)` and `help(cardshark.solve)` explain the rest. **Planned:** training, more games, and a lobby to play against models. Licence: [Apache-2.0](LICENSE).
