//! External-sampling MCCFR for two seats (FR-4.4, C-11): regrets from a few
//! sampled lines of play instead of the whole tree.
//!
//! Adapted from OpenSpiel v2.0.2 (Apache-2.0, Copyright 2019 DeepMind
//! Technologies Limited), `open_spiel/python/algorithms/external_sampling_mccfr.py`
//! with `AverageType.SIMPLE`, and `mccfr.py`; the method is by Lanctot, Waugh,
//! Zinkevich and Bowling (2009). In each iteration each seat traverses once: it
//! tries all its own actions, while chance and the other seat draw one each. The
//! other seat's strategy is added to its average where it decides. Changes:
//! arrays by information-state index instead of dictionaries, regrets that start
//! at 0 instead of 1e-6, and our own random numbers. More seats are refused: this
//! average would not be weighted by a seat's own reach there. See NOTICE.
//!
//! # Random numbers
//! For the [contract](cardshark_core::rng), a *game* of the origin
//! [`Origin::Solver`] is one iteration, counted from 0, in environment 0, and its
//! *shuffle* s is the traversal of seat s. Chance draws as the dealer. The other
//! seat draws as an agent, one number below 2^53 for each decision; the decisions
//! of all branches of the traversal are counted together. So a run depends on
//! nothing but the tree, the seed and the number of iterations.

use std::fmt;

use cardshark_core::game::Seat;
use cardshark_core::rng::{GameAddress, Origin, RootKey, ShuffleDraws, ShuffleKey};
use cardshark_core::tree::{InfoStateIndex, NodeId, NodeKind, TreeHandle};

use crate::cfr::normalise;
use crate::policy::{Algorithm, TabularPolicy};

/// How many numbers a decision can draw: as many as an f64 keeps apart below 1.
const NUMBERS: u64 = 1 << 53;

/// The solver was asked for a game that does not have two seats.
#[derive(Clone, Debug, PartialEq)]
pub struct NotTwoSeats {
    seats: usize,
    game: &'static str,
}

impl fmt::Display for NotTwoSeats {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let NotTwoSeats { seats, game } = self;
        write!(f, "es-mccfr solves games with two seats, but {game} has {seats}: its average policy would be wrong. Use cfr+, dcfr or pcfr+")
    }
}

impl std::error::Error for NotTwoSeats {}

/// External-sampling MCCFR, one iteration at a time.
pub struct Solver<'t> {
    tree: &'t TreeHandle,
    seed: u64,
    done: u64,
    width: usize,
    scale: f64,
    regret: Vec<f64>,
    sum: Vec<f64>,
    current: Vec<f64>,
    values: Vec<f64>,
}

impl<'t> Solver<'t> {
    pub fn new(tree: &'t TreeHandle, seed: u64) -> Result<Solver<'t>, NotTwoSeats> {
        if tree.seats() != 2 {
            return Err(NotTwoSeats {
                seats: tree.seats(),
                game: tree.variant().game(),
            });
        }
        let current = TabularPolicy::uniform(tree).probs().to_vec();
        Ok(Solver {
            tree,
            seed,
            done: 0,
            width: tree.action_count(),
            scale: 1.0 / f64::from(tree.metadata().return_scale),
            regret: vec![0.0; current.len()],
            sum: vec![0.0; current.len()],
            current,
            values: Vec::new(),
        })
    }

    /// The iterations run so far.
    pub fn done(&self) -> u64 {
        self.done
    }

    /// One iteration: seat 0 traverses, then seat 1 against seat 0's new policy.
    pub fn iterate(&mut self) {
        let game = GameAddress::new(RootKey::from_seed(self.seed), Origin::Solver, 0, self.done)
            .expect("nobody runs 2^48 iterations");
        for seat in 0..2 {
            let key = game.shuffle(seat);
            let mut drawn = Drawn {
                key,
                chance: key.draws(),
                decided: 0,
            };
            self.walk(0, Seat::new(seat as usize), &mut drawn);
        }
        self.done += 1;
    }

    /// The average policy, uniform where a seat has never decided.
    pub fn average_policy(&self) -> TabularPolicy {
        let mut probs = self.sum.clone();
        for (index, row) in (0..).zip(probs.chunks_mut(self.width)) {
            normalise(row, self.tree.info_state_actions(index));
        }
        TabularPolicy::new(self.tree, probs)
            .expect("normalised rows are distributions over the legal actions")
            .made_by(Algorithm::EsMccfr, self.done, Some(self.seed))
    }

    /// The sampled value of `node` for the traversing seat, in chips.
    fn walk(&mut self, node: NodeId, seat: Seat, numbers: &mut impl Numbers) -> f64 {
        let tree = self.tree;
        let children = tree.children(node);
        let actor = match tree.kind(node) {
            NodeKind::Terminal => return tree.returns(node)[seat.index()] as f64 * self.scale,
            NodeKind::Chance => {
                let total = u32::try_from(tree.total_weight(node)).expect("weights fit the draw");
                let weights = tree.weights(node).iter().map(|&w| f64::from(w));
                let next = place(f64::from(numbers.chance(total)), weights);
                return self.walk(children[next], seat, numbers);
            }
            NodeKind::Decision(actor) => actor,
        };
        let index = tree
            .info_state_index(node, actor)
            .expect("the actor has an information state");
        let base = index as usize * self.width;
        let slots = tree.actions(node).iter().map(move |a| base + a.index());
        if actor != seat {
            for slot in slots.clone() {
                self.sum[slot] += self.current[slot];
            }
            let number = numbers.decision(actor) as f64 / NUMBERS as f64;
            let next = place(number, slots.map(|slot| self.current[slot]));
            return self.walk(children[next], seat, numbers);
        }
        let start = self.values.len();
        let mut value = 0.0;
        for (&child, slot) in children.iter().zip(slots.clone()) {
            let v = self.walk(child, seat, numbers);
            value += self.current[slot] * v;
            self.values.push(v);
        }
        for (slot, v) in slots.zip(self.values.drain(start..)) {
            self.regret[slot] += v - value;
        }
        self.match_regrets(index);
        value
    }

    /// The current strategy of one information state: its positive regrets,
    /// normalised, or uniform if there are none.
    fn match_regrets(&mut self, index: InfoStateIndex) {
        let row = index as usize * self.width..(index as usize + 1) * self.width;
        for slot in row.clone() {
            self.current[slot] = self.regret[slot].max(0.0);
        }
        normalise(&mut self.current[row], self.tree.info_state_actions(index));
    }
}

/// Where one traversal gets its random numbers; the tests put in every number
/// there is.
trait Numbers {
    /// A uniform number below `total`, for an event of chance.
    fn chance(&mut self, total: u32) -> u32;
    /// A uniform number below [`NUMBERS`], for a decision of `seat`.
    fn decision(&mut self, seat: Seat) -> u64;
}

struct Drawn {
    key: ShuffleKey,
    chance: ShuffleDraws,
    decided: u32,
}

impl Numbers for Drawn {
    fn chance(&mut self, total: u32) -> u32 {
        self.chance.below(total)
    }

    fn decision(&mut self, seat: Seat) -> u64 {
        let mut draws = self.key.agent(seat.index() as u32, self.decided);
        self.decided += 1;
        draws.below(NUMBERS)
    }
}

/// The first place where the running sum of the weights is above `number`. If
/// rounding keeps the whole sum below it, the last place with a weight.
fn place(number: f64, weights: impl Iterator<Item = f64>) -> usize {
    let (mut sum, mut last) = (0.0, 0);
    for (i, weight) in weights.enumerate().filter(|&(_, weight)| weight > 0.0) {
        (sum, last) = (sum + weight, i);
        if sum > number {
            break;
        }
    }
    last
}

#[cfg(test)]
mod tests;
