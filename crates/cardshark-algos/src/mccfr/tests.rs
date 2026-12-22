//! Every random number of one traversal, enumerated against a walk of the whole
//! tree; the address of every draw; medians over 30 seeds; and equal bits for equal
//! seeds. All are essential (charter 04, task 3). Each finds faults that the others
//! miss: the first replaces the real draws, which the second checks.

#[path = "../../tests/common/mod.rs"]
mod common;

use super::*;
use crate::best_response::exploitability;
use common::{tree, weighted};

/// Puts in every number, one path after the other: for chance each number
/// below the total, for a decision both ends of every interval between two
/// `cuts`, each with half the interval's probability.
struct Script {
    cuts: Vec<u64>,
    /// Which option was taken at each draw, and how many there were.
    path: Vec<(usize, usize)>,
    at: usize,
    probability: f64,
}

impl Script {
    fn take(&mut self, options: &[(u64, f64)]) -> u64 {
        if self.at == self.path.len() {
            self.path.push((0, options.len()));
        }
        let (number, probability) = options[self.path[self.at].0];
        self.at += 1;
        self.probability *= probability;
        number
    }

    /// Goes to the next path; false after the last.
    fn next(&mut self) -> bool {
        (self.at, self.probability) = (0, 1.0);
        while let Some((taken, options)) = self.path.pop() {
            if taken + 1 < options {
                self.path.push((taken + 1, options));
                return true;
            }
        }
        false
    }
}

impl Numbers for Script {
    /// Every number below the total stands for the outcome that the contract
    /// (section 4) gives it: each outcome owns as many as its weight. The weights
    /// are those that the solver passes in, so wrong or ignored ones show against
    /// the full walk on the tree with unequal weights.
    fn chance(&mut self, weights: &[u32]) -> usize {
        let each = 1.0 / f64::from(weights.iter().sum::<u32>());
        let numbers = (0..)
            .zip(weights)
            .flat_map(|(i, &w)| (0..w).map(move |_| (i, each)));
        usize::try_from(self.take(&numbers.collect::<Vec<_>>())).unwrap()
    }

    fn decision(&mut self, _: Seat) -> u64 {
        let ends = |cut: &[u64]| {
            let half = (cut[1] - cut[0]) as f64 / NUMBERS as f64 / 2.0;
            [(cut[0], half), (cut[1] - 1, half)]
        };
        self.take(&self.cuts.windows(2).flat_map(ends).collect::<Vec<_>>())
    }
}

/// What one traversal of `seat` adds on average, by definition: to its regrets
/// and to the other's average, each times the reach `cf` of chance and the other.
/// Returns the value of `node`.
fn full(
    t: &TreeHandle,
    seat: Seat,
    policy: &[f64],
    node: NodeId,
    cf: f64,
    out: &mut [Vec<f64>; 2],
) -> f64 {
    let kids = t.children(node).iter();
    match t.kind(node) {
        NodeKind::Terminal => t.returns(node)[seat.index()] as f64,
        NodeKind::Chance => {
            let total: u32 = t.weights(node).iter().sum();
            let each = kids
                .zip(t.weights(node))
                .map(|(&kid, &w)| (kid, f64::from(w) / f64::from(total)));
            each.map(|(kid, p)| p * full(t, seat, policy, kid, cf * p, out))
                .sum()
        }
        NodeKind::Decision(actor) => {
            let base = t.info_state_index(node, actor).unwrap() as usize * t.action_count();
            let slots: Vec<_> = t.actions(node).iter().map(|a| base + a.index()).collect();
            let reach = |slot: usize| if actor == seat { cf } else { cf * policy[slot] };
            let values: Vec<_> = kids
                .zip(&slots)
                .map(|(&kid, &s)| full(t, seat, policy, kid, reach(s), out))
                .collect();
            let value = values.iter().zip(&slots).map(|(v, &s)| v * policy[s]).sum();
            for (v, &slot) in values.iter().zip(&slots) {
                if actor == seat {
                    out[0][slot] += cf * (v - value);
                } else {
                    out[1][slot] += cf * policy[slot];
                }
            }
            value
        }
    }
}

/// Starts from regrets of 0 and from uneven ones, some negative, with averages
/// that hold something already, on Kuhn with equal and unequal chance weights and
/// on Leduc from its first board card on, where decisions have up to three actions.
#[test]
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "a cut is a whole number from 0 to 2^53"
)]
fn all_random_numbers_together_give_the_full_walk() {
    let weighted = weighted();
    assert!(weighted.weights(0).windows(2).any(|w| w[0] != w[1]));
    let uneven: [f64; 11] = [3.0, 0.0, -2.0, 1.0, 7.0, 2.0, 5.0, -1.0, -3.0, 4.0, -6.0];
    let leduc = tree("leduc");
    let board =
        (1..).find(|&n| leduc.kind(n) == NodeKind::Chance && leduc.kind(n - 1) != NodeKind::Chance);
    for (t, root, start) in [
        (tree("kuhn"), 0, &[0.0][..]),
        (tree("kuhn"), 0, &uneven),
        (weighted, 0, &uneven),
        (leduc, board.unwrap(), &uneven),
    ] {
        let mut solver = Solver::new(&t, 0);
        let width = solver.width;
        let (mut policy, mut cuts) = (solver.current.clone(), vec![0, NUMBERS / 2, NUMBERS]);
        for (index, k) in (0..)
            .zip((0..start.len()).cycle())
            .take(t.info_state_count())
        {
            let legal = t.info_state_actions(index);
            let regrets = start.iter().cycle().skip(k);
            let total: f64 = regrets.clone().take(legal.len()).map(|r| r.max(0.0)).sum();
            let (base, mut end) = (width * index as usize, 0.0);
            for (a, &regret) in legal.iter().zip(regrets) {
                let slot = base + a.index();
                solver.regret[slot] = regret;
                policy[slot] = if total > 0.0 {
                    regret.max(0.0) / total
                } else {
                    1.0 / legal.len() as f64
                };
                end += policy[slot];
                cuts.push(NUMBERS.min((end * NUMBERS as f64).ceil() as u64));
            }
            match_regrets(
                &solver.regret[base..base + width],
                &mut solver.current[base..base + width],
                legal,
            );
        }
        cuts.sort_unstable();
        cuts.dedup();
        solver.sum.fill(7.0);
        solver.done = 5; // A weight that grows with the iterations would show.
        let before = [solver.regret.clone(), solver.sum.clone()];
        let current = solver.current.clone();
        for seat in [0, 1].map(Seat::new) {
            let mut want = [vec![0.0; policy.len()], vec![0.0; policy.len()]];
            full(&t, seat, &policy, root, 1.0, &mut want);
            let (mut got, mut mass) = ([vec![0.0; policy.len()], vec![0.0; policy.len()]], 0.0);
            let mut script = Script {
                cuts: cuts.clone(),
                path: vec![],
                at: 0,
                probability: 1.0,
            };
            loop {
                solver.walk(root, seat, &mut script);
                mass += script.probability;
                for (k, table) in [&mut solver.regret, &mut solver.sum]
                    .into_iter()
                    .enumerate()
                {
                    for (slot, x) in table.iter_mut().enumerate() {
                        got[k][slot] += script.probability * (*x - before[k][slot]);
                        *x = before[k][slot];
                    }
                }
                solver.current.copy_from_slice(&current);
                if !script.next() {
                    break;
                }
            }
            let gaps = got
                .iter()
                .flatten()
                .zip(want.iter().flatten())
                .map(|(g, w)| (g - w).abs());
            assert!(
                (mass - 1.0).abs() < 1e-12 && gaps.fold(0.0, f64::max) < 1e-12,
                "{seat:?}: {got:?}, full walk {want:?}"
            );
        }
    }
}

/// The median exploitability over the seeds 0 to 29 after each number of
/// iterations.
fn medians(t: &TreeHandle, checkpoints: &[u64]) -> Vec<f64> {
    let run = |seed| {
        let mut solver = Solver::new(t, seed);
        let mut at = |&end: &u64| {
            (solver.done()..end).for_each(|_| solver.iterate());
            exploitability(t, &solver.average_policy()).unwrap().value
        };
        checkpoints.iter().map(&mut at).collect::<Vec<_>>()
    };
    let runs: Vec<_> = std::thread::scope(|s| {
        let threads: Vec<_> = (0..30).map(|seed| s.spawn(move || run(seed))).collect();
        threads.into_iter().map(|t| t.join().unwrap()).collect()
    });
    let median = |k: usize| {
        let mut all: Vec<f64> = runs.iter().map(|run| run[k]).collect();
        all.sort_by(f64::total_cmp);
        (all[14] + all[15]) / 2.0
    };
    (0..checkpoints.len()).map(median).collect()
}

/// The unequal weights guard the real draw of chance, which the enumeration
/// replaces: a solver that deals all cards equally often ends elsewhere there.
#[test]
fn the_median_of_thirty_seeds_falls_on_kuhn() {
    for (name, t) in [("equal", tree("kuhn")), ("unequal", weighted())] {
        let median = medians(&t, &[10_000])[0];
        assert!(median <= 0.015, "{name} weights: {median}");
    }
}

#[test]
#[ignore = "30 million iterations"]
fn the_median_goes_on_falling_on_kuhn() {
    let found = medians(&tree("kuhn"), &[10_000, 100_000, 1_000_000]);
    assert!(found[1] <= 0.005 && found[2] <= found[0] / 4.0, "{found:?}");
}

/// FNV-1a over the bits of all probabilities.
fn digest(game: &str, seed: u64, iterations: u64) -> u64 {
    let t = tree(game);
    let mut solver = Solver::new(&t, seed);
    (0..iterations).for_each(|_| solver.iterate());
    let policy = solver.average_policy();
    assert_eq!(
        (policy.algorithm(), policy.iterations(), policy.seed()),
        (Some(Algorithm::EsMccfr), Some(iterations), Some(seed))
    );
    let bytes = policy
        .probs()
        .iter()
        .flat_map(|p| p.to_bits().to_le_bytes());
    bytes.fold(0xcbf2_9ce4_8422_2325, |d, b| {
        (d ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
    })
}

/// The pins hold on every system: Windows and the container run this test.
#[test]
fn a_seed_fixes_every_bit() {
    assert_eq!(digest("kuhn", 7, 1_000), 12_356_695_907_009_974_063);
    assert_eq!(digest("leduc", 7, 1_000), 18_193_533_611_333_677_896);
    assert_ne!(digest("kuhn", 7, 1_000), digest("kuhn", 8, 1_000));
}

#[test]
#[should_panic(expected = "two seats only, but kuhn has 3")]
fn three_seats_are_refused() {
    Solver::new(&tree("kuhn3"), 0);
}

/// Where the text at the top of `mccfr.rs` and the contract of the random
/// numbers put every draw, written down a second time.
struct Told(ShuffleKey, ShuffleDraws, u32);

impl Numbers for Told {
    fn chance(&mut self, weights: &[u32]) -> usize {
        self.1.choose(weights.iter().copied())
    }

    fn decision(&mut self, seat: Seat) -> u64 {
        self.2 += 1;
        let seat = u32::try_from(seat.index()).unwrap();
        self.0.agent(seat, self.2 - 1).below(1 << 53)
    }
}

/// No two draws share an address, and none is an address of training. So the
/// numbers are independent, which the enumeration takes for granted. The seed
/// and the number of the iteration are above 2^32, so that none is cut short.
#[test]
fn every_draw_has_the_address_that_the_text_gives_it() {
    let (seed, first) = (0x9E37_79B9_7F4A_7C15, (1 << 40) + 5);
    for t in [weighted(), tree("leduc")] {
        let (mut solver, mut told) = (Solver::new(&t, seed), Solver::new(&t, seed));
        solver.done = first;
        for game in first..first + 100 {
            solver.iterate();
            for seat in [0, 1] {
                let root = RootKey::from_seed(seed);
                let game = GameAddress::new(root, Origin::Solver, 0, game).unwrap();
                let key = game.shuffle(seat);
                let mut numbers = Told(key, key.draws(), 0);
                told.walk(0, Seat::new(seat as usize), &mut numbers);
            }
        }
        assert!(solver.regret == told.regret && solver.sum == told.sum);
    }
}

/// Rounding can keep the whole sum below the number.
#[test]
fn a_number_above_the_sum_takes_the_last_place_with_a_weight() {
    assert_eq!(place(0.95, [0.5, 0.4, 0.0].into_iter()), 1);
}
