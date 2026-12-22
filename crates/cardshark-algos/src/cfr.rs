//! CFR+, DCFR, PCFR+ and HS-DCFR(30) on the flat tree (FR-4.4, C-11): one
//! traversal, the update rules apart.
//!
//! Adapted from OpenSpiel v2.0.2 (Apache-2.0, Copyright 2019 DeepMind
//! Technologies Limited), `open_spiel/python/algorithms/cfr.py` and
//! `discounted_cfr.py`: alternating updates; the regret
//! `cf · (v(child) − v(history))` with chance inside `cf`; the average weighted
//! by the player's own reach times t (CFR+) or t^γ (DCFR); uniform play where no
//! regret is positive. Changes: arrays by information-state index instead of
//! dictionaries, and chance as whole weights. PCFR+ is not from OpenSpiel: it
//! follows Farina, Kroer and Sandholm, arXiv:2007.14358v2, Algorithm 5 and
//! App. F. See NOTICE.
//!
//! HS-DCFR(30) is DCFR with the schedules of Zhang, McAleer and Sandholm,
//! arXiv:2404.09097v2, Eq. 4 (see `schedule`). It departs from the paper's text:
//! the average weights iteration t by t^γ, with the γ of that iteration, where
//! Eq. 3 multiplies the sum by (t/(t+1))^γ after each one. The two agree only
//! for a constant γ. The paper's figures come out with t^γ and not with Eq. 3.
//! Its proof of convergence (Theorem 3.1) covers Eq. 3, not this rule.

use cardshark_core::game::{Action, Seat};
use cardshark_core::tree::{InfoStateIndex, NodeId, NodeKind, TreeHandle};
use std::cmp::Reverse;

use crate::policy::{Algorithm, TabularPolicy};

/// DCFR's α, β and γ (Brown and Sandholm 2019; OpenSpiel's defaults).
const DCFR: (f64, f64, f64) = (1.5, 0.0, 2.0);

const NONE: usize = usize::MAX;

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
    /// PCFR+: what each (information state, action) of the updating seat
    /// earned directly, before its next decision, in the last traversal.
    observed: Vec<f64>,
    /// PCFR+: the slot (state × width + action) of the same seat that leads to
    /// each information state, or `NONE`.
    parent: Vec<usize>,
    /// PCFR+: information states, children before their parents.
    upward: Vec<InfoStateIndex>,
}

impl<'t> Solver<'t> {
    /// Panics if `iterations` is 0, or for es-mccfr, which samples and is in
    /// [`crate::mccfr`]. HS-DCFR(30) spreads its schedules over `iterations`: run
    /// all of them.
    pub fn new(tree: &'t TreeHandle, algorithm: Algorithm, iterations: u64) -> Solver<'t> {
        assert!(iterations > 0, "iterations is 0, but must be at least 1");
        assert!(
            matches!(
                algorithm,
                Algorithm::CfrPlus | Algorithm::Dcfr | Algorithm::PcfrPlus | Algorithm::HsDcfr30
            ),
            "{} samples; this solver runs cfr+, dcfr, pcfr+ and hs-dcfr-30",
            algorithm.as_str()
        );
        let width = tree.action_count();
        let size = tree.info_state_count() * width;
        let states = tree.info_state_count();
        let mut solver = Solver {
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
            observed: vec![0.0; size],
            parent: vec![NONE; states],
            upward: Vec::new(),
        };
        if algorithm == Algorithm::PcfrPlus {
            let mut first = vec![NodeId::MAX; states];
            solver.link(0, &mut vec![NONE; tree.seats()], &mut first);
            solver.upward = (0..).take(states).collect();
            solver.upward.sort_by_key(|&i| Reverse(first[i as usize]));
        }
        solver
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
        let (alpha, beta, gamma) = match self.algorithm {
            Algorithm::HsDcfr30 => schedule(t, self.planned as f64),
            _ => DCFR,
        };
        let weight = match self.algorithm {
            Algorithm::CfrPlus => t,
            Algorithm::Dcfr | Algorithm::HsDcfr30 => t.powf(gamma),
            Algorithm::PcfrPlus => t * t,
            Algorithm::EsMccfr => unreachable!("new refuses it"),
        };
        for seat in 0..self.tree.seats() {
            let states = self.tree.info_states_of(Seat::new(seat));
            let rows = states.start as usize * self.width..states.end as usize * self.width;
            self.observed[rows.clone()].fill(0.0);
            self.walk(0, seat, 1.0, 1.0, weight, NONE);
            let (up, down) = match self.algorithm {
                Algorithm::CfrPlus | Algorithm::PcfrPlus => (1.0, 0.0),
                Algorithm::Dcfr | Algorithm::HsDcfr30 => (
                    t.powf(alpha) / (t.powf(alpha) + 1.0),
                    t.powf(beta) / (t.powf(beta) + 1.0),
                ),
                Algorithm::EsMccfr => unreachable!("new refuses it"),
            };
            self.regret[rows]
                .iter_mut()
                .for_each(|r| *r *= if *r > 0.0 { up } else { down });
            if self.algorithm == Algorithm::PcfrPlus {
                self.predict(seat);
                continue;
            }
            for index in states {
                let legal = self.tree.info_state_actions(index);
                let row = index as usize * self.width..(index as usize + 1) * self.width;
                match_regrets(&self.regret[row.clone()], &mut self.current[row], legal);
            }
        }
    }

    /// The average policy: each row of the weighted sum normalised, uniform
    /// where the sum is 0.
    pub fn average_policy(&self) -> TabularPolicy {
        average(self.tree, &self.sum).made_by(self.algorithm, self.done, None)
    }

    /// The cumulative regrets of one information state, after the last
    /// iteration's clip or discount, in chips.
    pub fn regret(&self, index: InfoStateIndex) -> &[f64] {
        &self.regret[index as usize * self.width..(index as usize + 1) * self.width]
    }

    /// The value of `node` for `seat`. `own` is the seat's own reach, `cf` the
    /// product of everyone else's, chance included; `last` is the slot of the
    /// seat's last decision on the way here.
    fn walk(
        &mut self,
        node: NodeId,
        seat: usize,
        own: f64,
        cf: f64,
        weight: f64,
        last: usize,
    ) -> f64 {
        let tree = self.tree;
        match tree.kind(node) {
            NodeKind::Terminal => {
                let value = tree.returns(node)[seat] as f64 * self.scale;
                if last != NONE {
                    self.observed[last] += cf * value;
                }
                value
            }
            NodeKind::Chance => {
                let total = tree.total_weight(node) as f64;
                let mut value = 0.0;
                for (&child, &w) in tree.children(node).iter().zip(tree.weights(node)) {
                    let p = f64::from(w) / total;
                    value += p * self.walk(child, seat, own, cf * p, weight, last);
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
                        value += p * self.walk(child, seat, own, cf * p, weight, last);
                    }
                    return value;
                }
                let start = self.values.len();
                for (&child, action) in children.iter().zip(actions) {
                    let slot = base + action.index();
                    let v = self.walk(child, seat, own * self.current[slot], cf, weight, slot);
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

    /// PCFR+'s next strategies for `seat`, children first (Farina et al.,
    /// App. F): m_j[a] = observed[j, a] + Σ W of the states below (j, a), with
    /// W_j = ⟨x_j, m_j⟩ for the new x_j; Algorithm 5 in utilities:
    /// x_j ∝ [R_j + m_j − ⟨m_j, x_prev⟩]^+, uniform if that is 0.
    fn predict(&mut self, seat: usize) {
        let (tree, width) = (self.tree, self.width);
        let mut predicted = self.observed.clone();
        for &index in &self.upward {
            if tree.info_state_seat(index).index() != seat {
                continue;
            }
            let legal = tree.info_state_actions(index);
            let base = index as usize * width;
            let dot =
                |m: &[f64], x: &[f64]| legal.iter().map(|a| m[a.index()] * x[a.index()]).sum();
            let before: f64 = dot(&predicted[base..], &self.current[base..]);
            for a in legal {
                let slot = base + a.index();
                self.current[slot] = (self.regret[slot] + predicted[slot] - before).max(0.0);
            }
            normalise(&mut self.current[base..base + width], legal);
            let w: f64 = dot(&predicted[base..], &self.current[base..]);
            if let Some(slot) = self.parent.get(index as usize).filter(|&&s| s != NONE) {
                predicted[*slot] += w;
            }
        }
    }

    /// Records, once, the slot that leads to each information state and the
    /// first node of each in pre-order.
    fn link(&mut self, node: NodeId, last: &mut [usize], first: &mut [NodeId]) {
        let tree = self.tree;
        if let NodeKind::Decision(actor) = tree.kind(node) {
            let index = tree
                .info_state_index(node, actor)
                .expect("the actor has an information state") as usize;
            if first[index] == NodeId::MAX {
                first[index] = node;
                self.parent[index] = last[actor.index()];
            }
            let saved = last[actor.index()];
            for (&child, action) in tree.children(node).iter().zip(tree.actions(node)) {
                last[actor.index()] = index * self.width + action.index();
                self.link(child, last, first);
            }
            last[actor.index()] = saved;
        } else {
            for &child in tree.children(node) {
                self.link(child, last, first);
            }
        }
    }
}

/// HS-DCFR(30)'s α, β and γ in iteration `t` = 1, 2, …, `n`; they move from
/// (1, −1, 30) towards (4, −3, 25).
fn schedule(t: f64, n: f64) -> (f64, f64, f64) {
    let share = (t - 1.0) / n;
    (1.0 + 3.0 * share, -1.0 - 2.0 * share, 30.0 - 5.0 * share)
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

/// Regret matching on one row: the positive regrets, normalised.
pub(crate) fn match_regrets(regret: &[f64], row: &mut [f64], legal: &[Action]) {
    for a in legal {
        row[a.index()] = regret[a.index()].max(0.0);
    }
    normalise(row, legal);
}

/// The policy whose rows are those of `sum`, normalised.
pub(crate) fn average(tree: &TreeHandle, sum: &[f64]) -> TabularPolicy {
    let mut probs = sum.to_vec();
    for (index, row) in (0..).zip(probs.chunks_mut(tree.action_count().max(1))) {
        normalise(row, tree.info_state_actions(index));
    }
    TabularPolicy::new(tree, probs)
        .expect("normalised rows are distributions over the legal actions")
}
