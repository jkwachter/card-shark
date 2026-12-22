//! Exact best response, NashConv and exploitability for any number of seats
//! (FR-7.1, C-12), on the flat tree: every deal is visited, nothing is sampled.
//!
//! Adapted from OpenSpiel v2.0.2 (Apache-2.0, Copyright 2019 DeepMind
//! Technologies Limited), `open_spiel/python/algorithms/best_response.py`
//! (`BestResponsePolicy`) and `exploitability.py` (`nash_conv`): at each
//! information state of the responding seat, take the action with the highest
//! sum over its nodes of (chance's and the other seats' reach) × (the value of
//! the child, with the response played below); the first of equal actions wins.
//! NashConv is the sum over seats of the response's value less the policy's.
//! Changes: arrays by node and information-state index instead of dictionaries
//! memoised by history strings; chance as whole weights; an action for every
//! information state of the seat, also those the response never reaches, so
//! that `actions` can be checked as a certificate. See NOTICE.

use std::fmt;

use cardshark_core::game::{Action, Seat};
use cardshark_core::tree::{InfoStateIndex, NodeId, NodeKind, TreeHandle};
use cardshark_core::variant::Payoff;

use crate::policy::{Algorithm, PolicyError, TabularPolicy};

/// The unit of a figure.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Unit {
    /// A game is one deal; the value is in chips, already divided by the
    /// variant's `return_scale` (`units_per_point` in Python).
    ChipsPerGame,
}

impl Unit {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ChipsPerGame => "chips_per_game",
        }
    }
}

/// Which figure an [`Evaluation`] is.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Measure {
    PolicyValue,
    ResponseValue,
    Gain,
    NashConv,
    Exploitability,
}

impl Measure {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::PolicyValue => "policy_value",
            Self::ResponseValue => "response_value",
            Self::Gain => "gain",
            Self::NashConv => "nash_conv",
            Self::Exploitability => "exploitability",
        }
    }
}

/// One figure about a policy. It copies the policy's algorithm and iterations.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Evaluation {
    pub value: f64,
    pub unit: Unit,
    pub measure: Measure,
    /// None for NashConv and exploitability, which cover all seats.
    pub seat: Option<Seat>,
    /// True: computed over the whole tree.
    pub exact: bool,
    pub algorithm: Option<Algorithm>,
    pub iterations: Option<u64>,
}

/// What one seat can win at most while every other seat follows the policy.
#[non_exhaustive]
#[derive(Clone, Debug, PartialEq)]
pub struct BestResponse {
    pub seat: Seat,
    pub response_value: Evaluation,
    pub policy_value: Evaluation,
    /// `response_value − policy_value`.
    pub gain: Evaluation,
    /// The response, by information-state index: Some at each of this seat's
    /// information states, None at the others'. Meaningful only with the
    /// tree's keys.
    pub actions: Vec<Option<Action>>,
}

/// Why nothing was evaluated.
#[non_exhaustive]
#[derive(Clone, Debug, PartialEq)]
pub enum EvaluationError {
    Policy(PolicyError),
    Seat {
        seat: usize,
        seats: usize,
        game: &'static str,
    },
    NotTwoPlayerZeroSum {
        seats: usize,
        game: &'static str,
    },
}

impl fmt::Display for EvaluationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Policy(error) => error.fmt(f),
            Self::Seat { seat, seats, game } => write!(
                f,
                "seat is {seat}, but must be from 0 to {}: {game} has {seats} seats",
                seats - 1
            ),
            Self::NotTwoPlayerZeroSum { seats: 2, game } => write!(f, "exploitability is defined for two-player zero-sum games, but {game} is not zero-sum. Use nash_conv, the sum of the seats' gains"),
            Self::NotTwoPlayerZeroSum { seats, game } => write!(f, "exploitability is defined for two-player zero-sum games, but {game} has {seats} seats. Use nash_conv, the sum of the seats' gains"),
        }
    }
}

impl std::error::Error for EvaluationError {}

impl From<PolicyError> for EvaluationError {
    fn from(error: PolicyError) -> EvaluationError {
        EvaluationError::Policy(error)
    }
}

/// What each seat wins on average when every seat follows the policy.
pub fn policy_values(
    tree: &TreeHandle,
    policy: &TabularPolicy,
) -> Result<Vec<Evaluation>, EvaluationError> {
    policy.check(tree)?;
    let values = expected(tree, policy);
    Ok((0..tree.seats())
        .map(|s| figure(policy, Measure::PolicyValue, Some(Seat::new(s)), values[s]))
        .collect())
}

/// The best response of `seat` to the policy of every other seat.
pub fn best_response(
    tree: &TreeHandle,
    policy: &TabularPolicy,
    seat: Seat,
) -> Result<BestResponse, EvaluationError> {
    policy.check(tree)?;
    if seat.index() >= tree.seats() {
        return Err(EvaluationError::Seat {
            seat: seat.index(),
            seats: tree.seats(),
            game: tree.variant().game(),
        });
    }
    Ok(respond(
        tree,
        policy,
        seat,
        expected(tree, policy)[seat.index()],
    ))
}

/// The sum over all seats of what each gains by its best response; 0 at an
/// equilibrium, up to rounding.
pub fn nash_conv(tree: &TreeHandle, policy: &TabularPolicy) -> Result<Evaluation, EvaluationError> {
    policy.check(tree)?;
    let values = expected(tree, policy);
    let total = (0..tree.seats())
        .map(|s| respond(tree, policy, Seat::new(s), values[s]).gain.value)
        .sum();
    Ok(figure(policy, Measure::NashConv, None, total))
}

/// NashConv / 2, as in OpenSpiel; two-player zero-sum games only.
pub fn exploitability(
    tree: &TreeHandle,
    policy: &TabularPolicy,
) -> Result<Evaluation, EvaluationError> {
    if tree.seats() != 2 || tree.metadata().payoff != Payoff::ZeroSum {
        return Err(EvaluationError::NotTwoPlayerZeroSum {
            seats: tree.seats(),
            game: tree.variant().game(),
        });
    }
    let conv = nash_conv(tree, policy)?;
    Ok(figure(
        policy,
        Measure::Exploitability,
        None,
        conv.value / 2.0,
    ))
}

fn figure(policy: &TabularPolicy, measure: Measure, seat: Option<Seat>, value: f64) -> Evaluation {
    Evaluation {
        value,
        unit: Unit::ChipsPerGame,
        measure,
        seat,
        exact: true,
        algorithm: policy.algorithm(),
        iterations: policy.iterations(),
    }
}

/// The probability of each edge: weight / total below chance, the policy's
/// row below a decision.
fn edges(tree: &TreeHandle, policy: &TabularPolicy, node: NodeId) -> Vec<(NodeId, f64)> {
    let children = tree.children(node).iter().copied();
    match tree.kind(node) {
        NodeKind::Terminal => Vec::new(),
        NodeKind::Chance => {
            let total = tree.total_weight(node) as f64;
            let weights = tree.weights(node).iter().map(|&w| f64::from(w) / total);
            children.zip(weights).collect()
        }
        NodeKind::Decision(actor) => {
            let row = policy.row(state_of(tree, node, actor));
            let probs = tree.actions(node).iter().map(|a| row[a.index()]);
            children.zip(probs).collect()
        }
    }
}

fn state_of(tree: &TreeHandle, node: NodeId, actor: Seat) -> InfoStateIndex {
    tree.info_state_index(node, actor)
        .expect("the actor has an information state")
}

/// Each seat's value under the policy, children before parents: in pre-order a
/// child's number is above its parent's.
fn expected(tree: &TreeHandle, policy: &TabularPolicy) -> Vec<f64> {
    let (seats, scale) = (tree.seats(), f64::from(tree.metadata().return_scale));
    let mut values = vec![0.0; tree.node_count() * seats];
    for node in (0..tree.node_count()).rev() {
        let id = NodeId::try_from(node).expect("node numbers fit in u32");
        if tree.kind(id) == NodeKind::Terminal {
            for (s, &r) in tree.returns(id).iter().enumerate() {
                values[node * seats + s] = r as f64 / scale;
            }
        }
        for (child, p) in edges(tree, policy, id) {
            for s in 0..seats {
                values[node * seats + s] += p * values[child as usize * seats + s];
            }
        }
    }
    values[..seats].to_vec()
}

struct Responder<'t> {
    tree: &'t TreeHandle,
    seat: Seat,
    /// By node: the product of chance's and the other seats' probabilities.
    reach: Vec<f64>,
    /// By node: the seat's value with the response played below; NaN until known.
    value: Vec<f64>,
    actions: Vec<Option<Action>>,
}

fn respond(tree: &TreeHandle, policy: &TabularPolicy, seat: Seat, on_policy: f64) -> BestResponse {
    let mut reach = vec![0.0; tree.node_count()];
    reach[0] = 1.0;
    for node in 0..tree.node_count() {
        let id = NodeId::try_from(node).expect("node numbers fit in u32");
        let own = tree.kind(id) == NodeKind::Decision(seat);
        for (child, p) in edges(tree, policy, id) {
            reach[child as usize] = reach[node] * if own { 1.0 } else { p };
        }
    }
    let mut responder = Responder {
        tree,
        seat,
        reach,
        value: vec![f64::NAN; tree.node_count()],
        actions: vec![None; tree.info_state_count()],
    };
    let response = responder.value(0, policy);
    for index in tree.info_states_of(seat) {
        responder.choose(index, policy);
    }
    let at = Some(seat);
    BestResponse {
        seat,
        response_value: figure(policy, Measure::ResponseValue, at, response),
        policy_value: figure(policy, Measure::PolicyValue, at, on_policy),
        gain: figure(policy, Measure::Gain, at, response - on_policy),
        actions: responder.actions,
    }
}

impl Responder<'_> {
    fn value(&mut self, node: NodeId, policy: &TabularPolicy) -> f64 {
        let known = self.value[node as usize];
        if !known.is_nan() {
            return known;
        }
        let tree = self.tree;
        let value = match tree.kind(node) {
            NodeKind::Terminal => {
                tree.returns(node)[self.seat.index()] as f64
                    / f64::from(tree.metadata().return_scale)
            }
            NodeKind::Decision(actor) if actor == self.seat => {
                let action = self.choose(state_of(tree, node, actor), policy);
                self.value(child(tree, node, action), policy)
            }
            _ => edges(tree, policy, node)
                .into_iter()
                .map(|(child, p)| {
                    if p > 0.0 {
                        p * self.value(child, policy)
                    } else {
                        0.0
                    }
                })
                .sum(),
        };
        self.value[node as usize] = value;
        value
    }

    /// The action of the highest counterfactual value; the lowest number among
    /// equals.
    fn choose(&mut self, index: InfoStateIndex, policy: &TabularPolicy) -> Action {
        if let Some(action) = self.actions[index as usize] {
            return action;
        }
        let tree = self.tree;
        let mut best: Option<(f64, Action)> = None;
        for &action in tree.info_state_actions(index) {
            let mut q = 0.0;
            for &node in tree.info_state_nodes(index) {
                q += self.reach[node as usize] * self.value(child(tree, node, action), policy);
            }
            if best.is_none_or(|(b, a)| q > b || (q == b && action < a)) {
                best = Some((q, action));
            }
        }
        let (_, action) = best.expect("a decision has a legal action");
        self.actions[index as usize] = Some(action);
        action
    }
}

fn child(tree: &TreeHandle, node: NodeId, action: Action) -> NodeId {
    let k = tree
        .actions(node)
        .iter()
        .position(|&a| a == action)
        .expect("every node of an information state has its actions");
    tree.children(node)[k]
}
