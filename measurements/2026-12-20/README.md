# Speed of Leduc, 256 tables on one thread, 2026-12-20

Commit `799daf9` (clean), Rust 1.100.1, release; Python 3.11.2 with NumPy 1.26.4. One Windows laptop, AMD 16 processors, on mains, power plan "Balance"; nothing else built. Advisory: not the reference machine, not Linux. The JSON files are the records of `ci/measure.py`, without the names of user and computer.

## Through Python: `python ci/measure.py -- <venv>/Scripts/python.exe -I -B -m pytest python/benches`
Each figure is the median of ten runs of 2,000 steps, in µs per step of 256 tables.

| Measurement | Started | Processor, % of best | random mean | recorded mean | recorded median | binding mean | kept_128 mean | engine mean |
|---|---|---|---|---|---|---|---|---|
| 1 | 17:30:28 | 90 | 168.8 | 141.6 | 136.7 | 140.3 | 158.6 | 243.8 |
| 2 | 17:41:38 | 96 | 149.0 | 132.2 | 124.4 | 131.3 | 149.5 | 221.6 |
| 3 | 17:52:50 | 95 | 149.3 | 131.6 | 124.0 | 128.9 | 147.2 | 221.6 |

A fourth one, at 17:46:43, came less than 10 minutes after the second and does not count (148.2, 133.9, 125.0). Every run passed its fingerprint and held-step comparison.

**Judged by the rule of task 14** (margin m = the larger of 3% and the spread d of the three):
- **PR-2, `random` (actions chosen in NumPy), mean:** d = 13.3%; 168.8 × 1.133 = 191.2 µs ≤ 1,024 µs. **Met.** At least 1.34 million steps per second against 250,000.
- **PR-4, `recorded`, mean:** d = 7.6%; 141.6 × 1.076 = 152.4 µs ≤ 512 µs. **Median:** d = 10.2%; 136.7 × 1.102 = 150.7 µs ≤ 512 µs. **Met:** 0.6 µs per table against 2 µs.

## Native: criterion, and the tool of iteration 01 beside it
| Tool | random | recorded |
|---|---|---|
| `ci/measure.py -- leduc-….exe --bench` (criterion), 17:33:43 | 194.3 µs (± 8.6) | 116.4 µs (± 6.4) |
| `../iter-01/ci/measure.py --metric steps/s leduc_speed.exe [recorded]`, 17:36 and 17:37 | 198.3 µs (1,291,278 steps/s) | 118.4 µs (2,162,076 steps/s) |

One record of each tool is VOID (the processor changed its speed by 3.2% and 6.9%) and was repeated. The two tools agree within 2.1% and 1.7%.

## The difference between Python and the engine
- **`recorded` through Python takes more than natively:** by the means of the ten runs 15 to 25 µs (13 to 22%, beyond their spread of 7.6%), by their medians 8 to 20 µs (6.5 to 17%, not clearly beyond their spread of 10.2%). Criterion gives one figure, 116.4 µs. This is the boundary, 0.03 to 0.1 µs per table. What it consists of, converting the actions, the locks and eleven NumPy arrays per step, is inferred, not measured apart. `binding`, which skips `VecEnv` and `VecStep`, is only 1 to 3 µs faster, so the Python classes cost little.
- **`random` through Python is faster than `random` natively:** the native one includes the engine's own random choice, about 78 µs (194.3 − 116.4). NumPy chooses for all 256 rows in 17 to 27 µs (`random` − `recorded`). `engine`, the engine's choice through Python, is 27 to 49 µs above the native `random`: the boundary, and the list of actions.
- **Measurement 1 is about 13% slower** than 2 and 3. The processor ran at 90% of its best then, against 95 and 96%; that this is the cause is inferred from the correlation, not shown.
- Python deals the games with origin "training", criterion with `Origin::Benchmark`. The deals differ, the game does not.
- `kept_128` costs 16 to 17 µs more than `recorded`; presumably because held steps cannot lend their memory again (inferred, not measured).
