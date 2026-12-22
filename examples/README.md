# The demonstrations

Three scripts show what cardshark can do so far, on Windows:

- `demo.py`: Kuhn and Leduc poker, played from Python at many tables at once;
- `solve.py`: how good a policy is. Solvers compute an equilibrium, and an exact best response measures any policy. It needs no OpenSpiel: OpenSpiel's figures come from a file in the repository;
- `train.py`: how to train a learner of your own until it is good enough, how to go on with an interrupted run, and how to repeat a solver that samples.

There is no release yet, so you build the install file yourself.

You need what [BUILDING.md](../BUILDING.md#what-you-need) lists under "What you need" for the Windows file: Python 3.11, Rust, maturin and uv. Run every command in PowerShell or the Command Prompt, in the top folder of the repository.

1. **Make the install file.** This takes a few minutes:

   ```
   python ci/wheel.py --native
   ```

   The last line names the file, such as `dist/cardshark-0.1.0-cp311-abi3-win_amd64.whl`. One test is skipped on Windows, because it needs Linux. The tests run in Python 3.11 and 3.15. The first time, uv downloads Python 3.15 to `C:\ProgramData\cardshark\python`, which needs a network connection.

2. **Install it into an empty environment:**

   ```
   uv venv demo-env --python 3.11
   uv pip install --python demo-env --constraint ci/python.txt dist/cardshark-0.1.0-cp311-abi3-win_amd64.whl
   ```

   This also installs NumPy, its only dependency. Without a network connection, write `uv pip install --offline --python demo-env ...` instead; that works because step 1 left NumPy in uv's cache.

3. **Run the demonstration.** It takes about 10 seconds:

   ```
   demo-env\Scripts\python examples/demo.py
   ```

4. **Run the second demonstration.** It takes about a second:

   ```
   demo-env\Scripts\python examples/solve.py
   ```

5. **Run the third demonstration.** It takes about 6 seconds and leaves no files behind:

   ```
   demo-env\Scripts\python examples/train.py
   ```

## What demo.py shows

- **Three hands in words:** two of Leduc and one of Kuhn with three players. Each line names the seat, its card and its move; the end names each seat's card and its result. To check them:
  - every player pays 1 chip before the cards are dealt, and the result counts only what the others put in;
  - Leduc has six cards, J, Q and K twice each. A bet or raise is 2 chips in the first round and 4 in the second, at most two per round. Then one open card is shown. A card that pairs it wins, otherwise the higher card; equal ranks share the chips, so both get theirs back;
  - Kuhn with three players has the cards J, Q, K and A, and one bet of 1 chip. The highest card still in wins.
  - Whoever folds loses what it put in.
- **An illegal move refused:** `action is 0 (fold), but seat 0 may only choose 1 (check) or 3 (bet) now. The game has not moved`. Then the hand goes on.
- **An array kept while 500,000 more rows were played: unchanged.** Cardshark never changes an array you hold.
- **A million hands of Leduc,** at 250 tables with 4,000 hands each, where every seat chooses evenly among its legal moves:
  - the fingerprint `be011d261d6543af`, in every run. It is computed from every number that Python received, so it changes if any hand changes;
  - the first player's average of about −0.076 chips, inside the range −0.096 to −0.060 that was calculated before the first run;
  - its speed, marked as rough, because it includes choosing the moves in NumPy and computing the fingerprint.

## What solve.py shows

All figures are in chips per game. The first player is seat 0. Exploitability is what an opponent who knows the policy and answers it as well as possible wins per game, averaged over both seats: the mean of what the two seats gain with their best responses, as in OpenSpiel. It is 0 at an equilibrium.

- **The source of OpenSpiel's figures:** its release, `open_spiel 2.0.2`, and the sha256 of the file, `e5ef45d7d745cef95d42e7af27f68c88c0908c1e3af97ec61e28df4997f2dbde`. If the file is missing, the script says so and goes on without OpenSpiel's figures.
- **Kuhn poker with the three solvers,** CFR+, DCFR and PCFR+, at 30,000 iterations each:
  - seat 0's value, within 1e-6 of −1/18, the value of every equilibrium (Kuhn, 1950). PCFR+ comes within about 1e-12;
  - the exploitability of each solution. Only PCFR+ reaches an exploitability below 1e-6 in 30,000 iterations. CFR+ and DCFR stay near 1e-5, though their values are already within 1e-6 of −1/18.
- **PCFR+'s policy in words:** one line for each situation, with its probabilities. In every equilibrium (Kuhn, 1950), seat 0 bets with the J at some rate α from 0 to 1/3, bets with the K at 3α, and calls with the Q at α + 1/3.
- **Uniform random play,** where every seat chooses evenly among its legal moves:
  - Kuhn: seat 0 gains 0.375000, seat 1 gains 0.541667, so the exploitability is 0.458333333333 = 11/24. OpenSpiel: 0.458333333333;
  - Leduc: 2.37361111111. OpenSpiel: 2.37361111111;
  - ours are shown to the 12 digits that OpenSpiel's file keeps.
- **Leduc poker:** CFR+ runs until the exploitability is at most 0.001, which takes about 500 iterations. Its time is marked as rough, because it is one run on one computer.
- **Kuhn poker with three players and four cards:**
  - uniform play has NashConv 2.0625 = 33/16. NashConv is the sum of what each seat gains with its best response;
  - the equilibrium that Szafron, Gibson and Sturtevant published in 2013 has NashConv 0, within 1e-12, the rounding of floating point: no seat gains by deviating;
  - its values for seats 0, 1 and 2 match the published payoffs −7/240, −1/48 and 1/20 within 5e-7.

## What train.py shows

Exploitability is explained in the section above. Lower is better, and 0 is an equilibrium.

- **A learner of your own.** The class `Reinforce` in the script is a training method as a user writes it: REINFORCE with an entropy bonus, in 29 lines without the empty ones. A `Trainer` does the rest. The learner plays Kuhn poker against itself at 256 tables.
  - **Plain REINFORCE, without the bonus, does not solve Kuhn.** Its policy goes round in circles instead of settling near an equilibrium. Two measurements, each with 10 seeds, 256 tables and 16 steps, on Windows 11 with a Ryzen 9 5900HX:
    - The learner of this script, at commit 4edf0b7 on 2026-12-22, with at most 6,000,000 steps: without the bonus (`entropy=0`) 0 of 10 runs reached 0.05, the best 0.066. With it 10 of 10 did, after at most 921,600 steps.
    - The same method with a table of scores instead of weights, on 2026-12-21 with cardshark 0.1.0 (Python part as at commit e80724b), with at most 10 minutes: without the bonus 2 of 10 runs touched 0.05 in passing, with it 10 of 10 reached it.
  - For another game, also change `longest=3` wherever the script makes a `Reinforce`. It is the most decisions in one game: 3 in Kuhn, 8 in Leduc. If it is too small, the learner learns something slightly wrong, and nothing tells you.
  - The rule is `exploitability at most 0.05 or 600 s`. It is judged only at a look, a measurement of the present policy, here every 102,400 steps. One step is one decision at one table.
  - Look 0 is before training: every legal move is equally likely, so the exploitability is 11/24, shown as 0.458333. Then it falls.
  - The line `stopped by` names the part of the rule that stopped the run. It should be `exploitability at most 0.05`, usually after 500,000 to 1,300,000 steps. The number of steps and the last digits can differ on another system or computer: it may round differently, and such small differences grow during training. Look 7 showed 0.0492002 on Windows and 0.04924 on Linux.
  - The run stops at the first look that meets the rule. This does not mean that the learner has settled: trained further, its exploitability can rise above 0.05 again.
- **A run interrupted and resumed.** The same learner trains twice for 409,600 steps. The second run saves itself at each look. The script sends itself a Ctrl-C at look 3, before that look is saved, and `Trainer.resume` goes on from look 2 with a new learner.
  - Both runs end alike: all looks are equal, except for their times, and all weights are equal bit for bit.
  - This holds on the same machine and operating system with the same NumPy and the same number of threads, if all chance in the learner comes from what its `state_dict` saves, and no limit of time stops the run.
- **ES-MCCFR twice,** a solver that deals cards at random instead of walking the whole game. Both runs have seed 7, so they print the same exploitability, and all probabilities of their policies are equal bit for bit. It was `0.0032215455952810113` on Windows and on Linux, both on an x86-64 processor. Another seed gives another policy.

To start again, delete the folder `demo-env`.
