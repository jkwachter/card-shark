//! The whole tree of one game, as plain arrays, for the methods that visit every
//! deal: solvers and best responses (FR-3.6).
//!
//! It is for training only. It keeps every card that chance dealt, so it must
//! never reach a table or a player.

use std::cmp::Ordering;
use std::collections::HashMap;
use std::error::Error;
use std::fmt;
use std::ops::Range;

use crate::game::{legal_actions, Action, Actor, CarriedInError, Game, Mask, Node, Seat, SeatSet};
use crate::variant::{Metadata, Variant};
use crate::view::{SeatView, Viewer};

/// A node, numbered in pre-order: the root is 0, and a node comes before its
/// children.
pub type NodeId = u32;
/// The rank of an information state's key among all keys of its tree. It is
/// valid only together with the tree's keys: store keys, never indices alone.
pub type InfoStateIndex = u32;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum NodeKind {
    Chance,
    Decision(Seat),
    Terminal,
}

/// A game that has been walked once, from the start through every deal. It holds
/// no state of the game, and its type does not name the game.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TreeHandle {
    variant: Variant,
    metadata: Metadata,
    action_count: usize,
    nodes: Nodes,
    states: InfoStates,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Nodes {
    kinds: Vec<NodeKind>,
    /// The edges of node n are `edges[n]..edges[n + 1]` in the next three lists.
    edges: Vec<u32>,
    children: Vec<NodeId>,
    actions: Vec<Action>,
    /// 0 below a decision.
    weights: Vec<u32>,
    /// The information state of a decision, or where an end's returns start.
    slots: Vec<u32>,
    returns: Vec<i64>,
}

/// Information state i: its key is `keys[key_starts[i]..key_starts[i + 1]]`,
/// and likewise its actions and its nodes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct InfoStates {
    keys: Vec<u8>,
    key_starts: Vec<usize>,
    seats: Vec<Seat>,
    actions: Vec<Action>,
    action_starts: Vec<u32>,
    nodes: Vec<NodeId>,
    node_starts: Vec<u32>,
    of_seat: Vec<Range<InfoStateIndex>>,
}

/// Why no tree was built.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum TreeError {
    /// Several seats owe a decision at once. Not supported yet.
    SeveralDecide {
        seats: SeatSet,
    },
    /// The tree has more nodes than `max_nodes`.
    TooLarge {
        max_nodes: usize,
    },
    /// More nodes were allowed than a [`NodeId`] can number.
    LimitTooHigh {
        max_nodes: usize,
    },
    CarriedIn(CarriedInError),
}

impl TreeHandle {
    /// Walks every deal from `game.start(carried)` once. `variant` and `metadata`
    /// are those that `game` was made from. Every action is undone again, and
    /// the state compared with a copy from before it (FR-3.6).
    ///
    /// # Panics
    /// If `metadata` is for another number of seats, or if the game breaks a
    /// promise of its own: it refuses an action that it offered, `undo` does not
    /// restore the state, an outcome has weight 0, nothing can happen at a
    /// chance node or a decision, one key comes with two sets of actions, or a
    /// seat's information states do not lie together in key order.
    pub fn build<G: Game>(
        game: &G,
        variant: Variant,
        metadata: Metadata,
        carried: &[i64],
        max_nodes: usize,
    ) -> Result<TreeHandle, TreeError> {
        if u32::try_from(max_nodes).is_err() {
            return Err(TreeError::LimitTooHigh { max_nodes });
        }
        assert_eq!(metadata.seats, game.seats(), "metadata of another game");
        let mut state = game.start(carried).map_err(TreeError::CarriedIn)?;
        let mut walk = Walk::default();
        walk.visit(game, &mut state, max_nodes)?;
        let (nodes, states) = walk.finish(game.seats());
        let action_count = game.action_count();
        Ok(TreeHandle {
            variant,
            metadata,
            action_count,
            nodes,
            states,
        })
    }

    /// The options that were built, for `spec` and for stored policies.
    pub fn variant(&self) -> &Variant {
        &self.variant
    }

    /// Among others `return_scale`, `payoff` and `action_version`.
    pub fn metadata(&self) -> &Metadata {
        &self.metadata
    }

    /// The number of nodes.
    pub fn len(&self) -> usize {
        self.nodes.kinds.len()
    }

    /// Never true: every tree has a root.
    pub fn is_empty(&self) -> bool {
        self.nodes.kinds.is_empty()
    }

    pub fn seats(&self) -> usize {
        self.metadata.seats
    }

    /// As [`Game::action_count`]: the width of a row of a policy.
    pub fn action_count(&self) -> usize {
        self.action_count
    }

    pub fn kind(&self, node: NodeId) -> NodeKind {
        self.nodes.kinds[at(node)]
    }

    /// Empty at an end.
    pub fn children(&self, node: NodeId) -> &[NodeId] {
        &self.nodes.children[span(&self.nodes.edges, node)]
    }

    /// `actions[i]` leads to `children[i]`. At a decision the legal actions,
    /// lowest first; at chance in the order of [`Game::outcomes`].
    pub fn actions(&self, node: NodeId) -> &[Action] {
        &self.nodes.actions[span(&self.nodes.edges, node)]
    }

    /// At chance, `weights[i]` belongs to `children[i]` and is at least 1. Empty
    /// elsewhere.
    pub fn weights(&self, node: NodeId) -> &[u32] {
        match self.kind(node) {
            NodeKind::Chance => &self.nodes.weights[span(&self.nodes.edges, node)],
            _ => &[],
        }
    }

    /// The sum of the weights, so a child's probability is weight / total
    /// exactly. 0 except at chance.
    pub fn total_weight(&self, node: NodeId) -> u64 {
        self.weights(node).iter().copied().map(u64::from).sum()
    }

    /// One for each seat at an end, in whole units as [`Game::returns`] gives
    /// them. Empty elsewhere.
    pub fn returns(&self, node: NodeId) -> &[i64] {
        let start = at(self.nodes.slots[at(node)]);
        match self.kind(node) {
            NodeKind::Terminal => &self.nodes.returns[start..start + self.seats()],
            _ => &[],
        }
    }

    /// None unless `seat` decides here.
    pub fn info_state_index(&self, node: NodeId, seat: Seat) -> Option<InfoStateIndex> {
        assert!(
            seat.index() < self.seats(),
            "there is no seat {}",
            seat.index()
        );
        (self.kind(node) == NodeKind::Decision(seat)).then(|| self.nodes.slots[at(node)])
    }

    pub fn info_state_count(&self) -> usize {
        self.states.seats.len()
    }

    /// The frozen key. Keys are sorted, so index order is key order.
    pub fn info_state_key(&self, index: InfoStateIndex) -> &[u8] {
        let starts = &self.states.key_starts[at(index)..];
        &self.states.keys[starts[0]..starts[1]]
    }

    pub fn info_state_seat(&self, index: InfoStateIndex) -> Seat {
        self.states.seats[at(index)]
    }

    /// The same at every node of this information state.
    pub fn info_state_actions(&self, index: InfoStateIndex) -> &[Action] {
        &self.states.actions[span(&self.states.action_starts, index)]
    }

    /// Its nodes, in pre-order.
    pub fn info_state_nodes(&self, index: InfoStateIndex) -> &[NodeId] {
        &self.states.nodes[span(&self.states.node_starts, index)]
    }

    /// A seat's indices lie together; this is where.
    pub fn info_states_of(&self, seat: Seat) -> Range<InfoStateIndex> {
        self.states.of_seat[seat.index()].clone()
    }

    /// A binary search. None for a key that is not in this tree.
    pub fn info_state_of_key(&self, key: &[u8]) -> Option<InfoStateIndex> {
        let (mut low, mut high) = (0, number(self.info_state_count()));
        while low < high {
            let middle = low + (high - low) / 2;
            match self.info_state_key(middle).cmp(key) {
                Ordering::Less => low = middle + 1,
                Ordering::Greater => high = middle,
                Ordering::Equal => return Some(middle),
            }
        }
        None
    }
}

fn at(number: u32) -> usize {
    usize::try_from(number).expect("a u32 fits a usize")
}

/// A count of nodes or edges, which `max_nodes` keeps within a u32.
fn number(count: usize) -> u32 {
    u32::try_from(count).expect("below max_nodes")
}

fn span(starts: &[u32], i: u32) -> Range<usize> {
    at(starts[at(i)])..at(starts[at(i) + 1])
}

/// An information state as it was found: seat, legal actions and nodes.
type Found = (Seat, Vec<Action>, Vec<NodeId>);

#[derive(Default)]
struct Walk {
    nodes: Nodes,
    found: HashMap<Vec<u8>, Found>,
    view: SeatView,
    mask: Mask,
}

impl Walk {
    fn visit<G: Game>(
        &mut self,
        game: &G,
        state: &mut G::State,
        max_nodes: usize,
    ) -> Result<NodeId, TreeError> {
        let nodes = &mut self.nodes;
        if nodes.kinds.len() >= max_nodes {
            return Err(TreeError::TooLarge { max_nodes });
        }
        let (id, first) = (number(nodes.kinds.len()), nodes.actions.len());
        nodes.edges.push(number(first));
        let (kind, by, slot) = match game.node(state) {
            Node::Terminal => {
                let start = nodes.returns.len();
                nodes.returns.resize(start + game.seats(), 0);
                game.returns(state, &mut nodes.returns[start..]);
                (NodeKind::Terminal, Actor::Chance, number(start))
            }
            Node::Chance => {
                game.outcomes(state, |action, weight| {
                    assert!(weight > 0, "outcome {action:?} has weight 0");
                    nodes.actions.push(action);
                    nodes.weights.push(weight);
                });
                (NodeKind::Chance, Actor::Chance, u32::MAX)
            }
            Node::Decision(seats) => {
                let mut deciding = seats.iter();
                let seat = deciding.next().expect("somebody decides");
                if deciding.next().is_some() {
                    return Err(TreeError::SeveralDecide { seats });
                }
                self.view.fill(game, state, Viewer::Seat(seat));
                legal_actions(game, &self.view, &mut self.mask);
                nodes.actions.extend(self.mask.iter());
                nodes.weights.resize(nodes.actions.len(), 0);
                let legal = &nodes.actions[first..];
                let found = self.found.entry(self.view.knowledge().key());
                let found = found.or_insert_with(|| (seat, legal.to_vec(), vec![]));
                assert_eq!(found.1, legal, "one key, two sets of legal actions");
                found.2.push(id);
                // The index is known once all keys are; `finish` writes it.
                (NodeKind::Decision(seat), Actor::Seat(seat), u32::MAX)
            }
        };
        let end = nodes.actions.len();
        let stuck = end == first && kind != NodeKind::Terminal;
        assert!(!stuck, "nothing can happen: {kind:?}");
        nodes.children.resize(end, 0);
        nodes.kinds.push(kind);
        nodes.slots.push(slot);
        for i in first..end {
            let (action, before) = (self.nodes.actions[i], *state);
            let Ok(undo) = game.apply(state, by, action) else {
                panic!("the game refused {by:?} {action:?}, which it offered");
            };
            self.nodes.children[i] = self.visit(game, state, max_nodes)?;
            game.undo(state, undo);
            assert_eq!(*state, before, "undo after {by:?} {action:?}");
        }
        Ok(id)
    }

    /// Ranks the keys and lays out the information states in that order.
    fn finish(self, seats: usize) -> (Nodes, InfoStates) {
        let mut nodes = self.nodes;
        nodes.edges.push(number(nodes.actions.len()));
        let mut keys: Vec<_> = self.found.into_iter().collect();
        keys.sort_unstable();
        let mut out = InfoStates {
            key_starts: vec![0],
            action_starts: vec![0],
            node_starts: vec![0],
            of_seat: vec![0..0; seats],
            ..InfoStates::default()
        };
        for (index, (key, (seat, actions, found))) in keys.into_iter().enumerate() {
            let index = number(index);
            for &node in &found {
                nodes.slots[at(node)] = index;
            }
            out.keys.extend(key);
            out.key_starts.push(out.keys.len());
            out.seats.push(seat);
            out.actions.extend(actions);
            out.action_starts.push(number(out.actions.len()));
            out.nodes.extend(found);
            out.node_starts.push(number(out.nodes.len()));
            let seat = seat.index();
            let range = &mut out.of_seat[seat];
            if range.start == range.end {
                *range = index..index;
            }
            assert_eq!(range.end, index, "seat {seat}'s states do not lie together");
            range.end += 1;
        }
        (nodes, out)
    }
}

impl fmt::Display for TreeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let unsupported = "decide at once, which a tree does not support yet";
        match self {
            TreeError::SeveralDecide { seats } => {
                let mut seats: Vec<_> = seats.iter().map(|seat| seat.index().to_string()).collect();
                let last = seats.pop().expect("at least two");
                write!(f, "seats {} and {last} {unsupported}", seats.join(", "))
            }
            TreeError::TooLarge { max_nodes } => {
                let more = "nodes; pass a larger max_nodes";
                write!(f, "the tree has more than {max_nodes} {more}")
            }
            TreeError::LimitTooHigh { max_nodes } => {
                let most = "the most nodes a NodeId can number";
                write!(f, "max_nodes {max_nodes} is above {}, {most}", u32::MAX)
            }
            TreeError::CarriedIn(error) => error.fmt(f),
        }
    }
}

impl Error for TreeError {}
