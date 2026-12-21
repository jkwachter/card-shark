//! CFR+ and DCFR on the flat tree (FR-4.4, C-11): one traversal, the update
//! rules apart. PCFR+ and HS-DCFR(30) wait for the user's choice (ruling of
//! 2026-12-21) and are refused here.
//!
//! Adapted from OpenSpiel v2.0.2 (Apache-2.0, Copyright 2019 DeepMind
//! Technologies Limited), `open_spiel/python/algorithms/cfr.py` and
//! `discounted_cfr.py`: alternating updates; the regret
//! `cf · (v(child) − v(history))` with chance inside `cf`; the average weighted
//! by the player's own reach times t (CFR+) or t^γ (DCFR); uniform play where no
//! regret is positive. Changes: arrays by information-state index instead of
//! dictionaries, and chance as whole weights. See NOTICE.

use cardshark_core::game::{Action, Seat};
use cardshark_core::tree::{InfoStateIndex, NodeId, NodeKind, TreeHandle};

use crate::policy::{Algorithm, TabularPolicy};

/// DCFR's α, β and γ (Brown and Sandholm 2019; OpenSpiel's defaults).
const DCFR: (f64, f64, f64) = (1.5, 0.0, 2.0);

/// Runs `iterations` iterations and returns the average policy.
pub fn solve(tree: &TreeHandle, algorithm: Algorithm, iterations: u64) -> TabularPolicy {
    let mut solver = Solver::new(tree, algorithm, iterations);
    while solver.done() < iterations {
        solver.iterate();
    }
    solver.average_policy()
}

/// A deterministic solver of the CFR family, one iteration at a time.
pub struct Solver<'t> {
    tree: &'t TreeHandle,
    algorithm: Algorithm,
    planned: u64,
    done: u64,
    width: usize,
    scale: f64,
    regret: Vec<f64>,
    sum: Vec<f64>,
    current: Vec<f64>,
    values: Vec<f64>,
}

impl<'t> Solver<'t> {
    /// Panics if `iterations` is 0, or for an algorithm other than CFR+ and
    /// DCFR: es-mccfr samples (task 7b), and PCFR+ and HS-DCFR(30) are held.
    pub fn new(tree: &'t TreeHandle, algorithm: Algorithm, iterations: u64) -> Solver<'t> {
        assert!(iterations > 0, "iterations is 0, but must be at least 1");
        assert!(
            matches!(algorithm, Algorithm::CfrPlus | Algorithm::Dcfr),
            "{} is not built yet; this solver runs cfr+ and dcfr",
            algorithm.as_str()
        );
        let width = tree.action_count();
        let size = tree.info_state_count() * width;
        Solver {
            tree,
            algorithm,
            planned: iterations,
            done: 0,
            width,
            scale: 1.0 / f64::from(tree.metadata().return_scale),
            regret: vec![0.0; size],
            sum: vec![0.0; size],
            current: TabularPolicy::uniform(tree).probs().to_vec(),
            values: Vec::new(),
        }
    }

    /// The iterations run so far.
    pub fn done(&self) -> u64 {
        self.done
    }

    /// One iteration: each seat in turn, from seat 0, traverses the whole tree
    /// against the others' latest policies and updates only its own rows.
    /// Panics after the planned number of iterations.
    pub fn iterate(&mut self) {
        assert!(
            self.done < self.planned,
            "all {} planned iterations have run",
            self.planned
        );
        self.done += 1;
        let t = self.done as f64;
        let (alpha, beta, gamma) = DCFR;
        let weight = match self.algorithm {
            Algorithm::CfrPlus => t,
            Algorithm::Dcfr => t.powf(gamma),
            _ => unreachable!("new admits only cfr+ and dcfr"),
        };
        for seat in 0..self.tree.seats() {
            let states = self.tree.info_states_of(Seat::new(seat));
            let rows = states.start as usize * self.width..states.end as usize * self.width;
            self.walk(0, seat, 1.0, 1.0, weight);
            let (up, down) = match self.algorithm {
                Algorithm::CfrPlus => (1.0, 0.0),
                Algorithm::Dcfr => (
                    t.powf(alpha) / (t.powf(alpha) + 1.0),
                    t.powf(beta) / (t.powf(beta) + 1.0),
                ),
                _ => unreachable!("new admits only cfr+ and dcfr"),
            };
            self.regret[rows]
                .iter_mut()
                .for_each(|r| *r *= if *r > 0.0 { up } else { down });
            for index in states {
                let legal = self.tree.info_state_actions(index);
                let base = index as usize * self.width;
                let row = &mut self.current[base..base + self.width];
                for a in legal {
                    row[a.index()] = self.regret[base + a.index()].max(0.0);
                }
                normalise(row, legal);
            }
        }
    }

    /// The average policy: each row of the weighted sum normalised, uniform
    /// where the sum is 0.
    pub fn average_policy(&self) -> TabularPolicy {
        let mut probs = self.sum.clone();
        for (index, row) in (0..).zip(probs.chunks_mut(self.width.max(1))) {
            normalise(row, self.tree.info_state_actions(index));
        }
        TabularPolicy::new(self.tree, probs)
            .expect("normalised rows are distributions over the legal actions")
            .made_by(self.algorithm, self.done, None)
    }

    /// The cumulative regrets of one information state, after the last
    /// iteration's clip or discount, in chips.
    pub fn regret(&self, index: InfoStateIndex) -> &[f64] {
        &self.regret[index as usize * self.width..(index as usize + 1) * self.width]
    }

    /// The value of `node` for `seat`. `own` is the seat's own reach, `cf` the
    /// product of everyone else's, chance included.
    fn walk(&mut self, node: NodeId, seat: usize, own: f64, cf: f64, weight: f64) -> f64 {
        let tree = self.tree;
        match tree.kind(node) {
            NodeKind::Terminal => tree.returns(node)[seat] as f64 * self.scale,
            NodeKind::Chance => {
                let total = tree.total_weight(node) as f64;
                let mut value = 0.0;
                for (&child, &w) in tree.children(node).iter().zip(tree.weights(node)) {
                    let p = f64::from(w) / total;
                    value += p * self.walk(child, seat, own, cf * p, weight);
                }
                value
            }
            _ if own == 0.0 && cf == 0.0 => 0.0,
            NodeKind::Decision(actor) => {
                let index =
                    tree.info_state_index(node, actor)
                        .expect("the actor has an information state") as usize;
                let base = index * self.width;
                let (children, actions) = (tree.children(node), tree.actions(node));
                if actor.index() != seat {
                    let mut value = 0.0;
                    for (&child, action) in children.iter().zip(actions) {
                        let p = self.current[base + action.index()];
                        value += p * self.walk(child, seat, own, cf * p, weight);
                    }
                    return value;
                }
                let start = self.values.len();
                for (&child, action) in children.iter().zip(actions) {
                    let p = self.current[base + action.index()];
                    let v = self.walk(child, seat, own * p, cf, weight);
                    self.values.push(v);
                }
                let value: f64 = actions
                    .iter()
                    .zip(&self.values[start..])
                    .map(|(a, v)| self.current[base + a.index()] * v)
                    .sum();
                for (k, action) in actions.iter().enumerate() {
                    let slot = base + action.index();
                    self.regret[slot] += cf * (self.values[start + k] - value);
                    self.sum[slot] += weight * own * self.current[slot];
                }
                self.values.truncate(start);
                value
            }
        }
    }
}

/// Divides the legal entries of a row by their sum, or makes them uniform if
/// the sum is not positive.
fn normalise(row: &mut [f64], legal: &[Action]) {
    let total: f64 = legal.iter().map(|a| row[a.index()]).sum();
    for a in legal {
        row[a.index()] = if total > 0.0 {
            row[a.index()] / total
        } else {
            1.0 / legal.len() as f64
        };
    }
}
