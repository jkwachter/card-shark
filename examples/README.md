# The demonstration

`demo.py` shows what cardshark can do so far, on Windows: Kuhn and Leduc poker, played from Python at many tables at once. There is no release yet, so you build the install file yourself.

You need what [BUILDING.md](../BUILDING.md#what-you-need) lists under "What you need" for the Windows file: Python 3.11, Rust, maturin and uv. Run every command in PowerShell or the Command Prompt, in the top folder of the repository.

1. **Make the install file.** This takes a few minutes:

   ```
   python ci/wheel.py --native
   ```

   The last line names the file, such as `dist/cardshark-0.1.0-cp311-abi3-win_amd64.whl`. One test is skipped on Windows, because it needs Linux.

2. **Install it into an empty environment:**

   ```
   uv venv demo-env --python 3.11
   uv pip install --python demo-env --constraint ci/python.txt dist/cardshark-0.1.0-cp311-abi3-win_amd64.whl
   ```

   This also installs NumPy, its only dependency. Without a network connection, write `uv pip install --offline --python demo-env ...` instead; that works because step 1 left NumPy in uv's cache.

3. **Run the demonstration.** It takes about 15 seconds:

   ```
   demo-env\Scripts\python examples/demo.py
   ```

## What you should see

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

To start again, delete the folder `demo-env`.
