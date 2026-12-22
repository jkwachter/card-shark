//! The flat tree of a game (FR-3.6) on Kuhn poker, three-player Kuhn poker and
//! Leduc hold'em, compared node by node with the game in a walk of its own.
//! Then the refusals, and the promises of a game that the build checks.

use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicUsize, Ordering};

use cardshark_core::cards::Deck;
use cardshark_core::game::*;
use cardshark_core::tree::{NodeId, NodeKind, TreeError, TreeHandle};
use cardshark_core::variant::{Value, Variant};
use cardshark_core::view::{Knowledge, SeatView, ViewWriter, Viewer};
use cardshark_games::small_poker::{kuhn, leduc, metadata, SmallPoker, State};

const LIMIT: usize = 1_000_000;

/// Each game with its numbers of nodes and information states, derived from the
/// counts tested in iteration 02: Kuhn has 1 + 3 + 6 chance nodes and 6 deals of
/// 9 nodes; three-player Kuhn has 48 information sets (Szafron, Gibson and
/// Sturtevant 2013, section 2); Leduc has 936.
fn games() -> [(Variant, usize, usize); 3] {
    let three = [("players", Value::Number(3)), ("ranks", Value::Number(4))];
    let three = kuhn().variant(&three).unwrap();
    let (kuhn, leduc) = (kuhn().default_variant(), leduc().default_variant());
    [(kuhn, 58, 12), (three, 617, 48), (leduc, 9_457, 936)]
}

fn build<G: Game>(game: &G, variant: &Variant, max_nodes: usize) -> Result<TreeHandle, TreeError> {
    TreeHandle::build(game, variant.clone(), metadata(variant), &[], max_nodes)
}

/// Essential: the counts, weights that sum to the node's total, returns equal to
/// `Game::returns`, and keys, actions and seats as the game gives them; also in
/// a game whose weights differ and whose outcomes are not ascending.
#[test]
fn every_node_is_what_the_game_says() {
    for (variant, nodes, states) in games() {
        let game = SmallPoker::new(&variant);
        let tree = build(&game, &variant, LIMIT).unwrap();
        let counts = (tree.node_count(), tree.info_state_count());
        assert_eq!(counts, (nodes, states), "{}", variant.game());
        let sizes = (tree.seats(), tree.action_count());
        assert_eq!(sizes, (game.seats(), game.action_count()));
        assert_eq!(
            (tree.variant(), tree.metadata()),
            (&variant, &metadata(&variant))
        );
        let mut next = 0;
        agree(&game, &tree, &mut game.start(&[]).unwrap(), 0, &mut next);
        assert_eq!(usize::try_from(next).unwrap(), nodes, "each node once");
    }
    // Every weight of the three games is 1, in ascending order: a game that differs.
    let (faulty, variant) = (Faulty::new(Fault::Reordered), kuhn().default_variant());
    let tree = build(&faulty, &variant, LIMIT).unwrap();
    agree(&faulty, &tree, &mut faulty.start(&[]).unwrap(), 0, &mut 0);
}

/// Visits the game and the tree together. `next` is the number that pre-order
/// gives the next node.
fn agree<G: Game>(game: &G, tree: &TreeHandle, state: &mut G::State, node: NodeId, next: &mut u32) {
    assert_eq!(node, *next, "pre-order");
    *next += 1;
    let (actions, children) = (tree.actions(node), tree.children(node));
    assert_eq!(actions.len(), children.len());
    let by = match (game.node(state), tree.kind(node)) {
        (Node::Terminal, NodeKind::Terminal) => {
            let mut returns = vec![i64::MIN; game.seats()];
            game.returns(state, &mut returns);
            assert_eq!(tree.returns(node), returns);
            assert!(children.is_empty() && tree.weights(node).is_empty());
            Actor::Chance
        }
        (Node::Chance, NodeKind::Chance) => {
            let mut outcomes = vec![];
            game.outcomes(state, |action, weight| outcomes.push((action, weight)));
            let weights = tree.weights(node).iter().copied();
            let listed: Vec<_> = actions.iter().copied().zip(weights).collect();
            assert_eq!(listed, outcomes);
            let total: u64 = outcomes.iter().map(|&(_, weight)| u64::from(weight)).sum();
            assert_eq!(tree.total_weight(node), total);
            assert!(tree.returns(node).is_empty());
            Actor::Chance
        }
        (Node::Decision(deciding), NodeKind::Decision(seat)) => {
            assert_eq!(deciding, SeatSet::from(seat));
            let (mut view, mut mask) = (SeatView::new(), Mask::new());
            view.fill(game, state, Viewer::Seat(seat));
            legal_actions(game, &view, &mut mask);
            assert_eq!(actions, mask.iter().collect::<Vec<_>>());
            let index = tree.info_state_index(node, seat).unwrap();
            assert_eq!(tree.info_state_key(index), view.knowledge().key());
            assert_eq!(tree.info_state_seat(index), seat);
            assert_eq!(tree.info_state_actions(index), actions);
            assert!(tree.info_state_nodes(index).contains(&node));
            assert_eq!(tree.total_weight(node), 0);
            assert!(tree.weights(node).is_empty() && tree.returns(node).is_empty());
            Actor::Seat(seat)
        }
        (truth, kind) => panic!("node {node} is {kind:?}, but the game says {truth:?}"),
    };
    let others = (0..game.seats())
        .map(Seat::new)
        .filter(|&seat| by != Actor::Seat(seat));
    others.for_each(|seat| assert_eq!(tree.info_state_index(node, seat), None));
    for (&action, &child) in actions.iter().zip(children) {
        let mut after = *state;
        game.apply(&mut after, by, action).unwrap();
        agree(game, tree, &mut after, child, next);
    }
}

/// Essential: the same index in a second run, key to index and back, and no
/// index for an unknown key. Merged in: node lists and seat ranges.
#[test]
fn the_index_is_stable_and_follows_the_keys() {
    for (variant, _, states) in games() {
        let game = SmallPoker::new(&variant);
        let tree = build(&game, &variant, LIMIT).unwrap();
        assert_eq!(build(&game, &variant, LIMIT).unwrap(), tree, "a second run");
        let (mut listed, mut longer) = (0, vec![]);
        for index in 0..u32::try_from(states).unwrap() {
            let (key, seat) = (tree.info_state_key(index), tree.info_state_seat(index));
            assert_eq!(tree.info_state_of_key(key), Some(index));
            assert!(index == 0 || tree.info_state_key(index - 1) < key, "sorted");
            assert!(tree.info_states_of(seat).contains(&index));
            let nodes = tree.info_state_nodes(index);
            assert!(nodes.windows(2).all(|pair| pair[0] < pair[1]), "pre-order");
            let at = |&node| tree.info_state_index(node, seat) == Some(index);
            assert!(nodes.iter().all(at));
            listed += nodes.len();
            longer = [key, &[0]].concat();
        }
        assert_eq!(tree.info_state_of_key(&longer), None);
        let mut changed = longer[..longer.len() - 1].to_vec();
        *changed.last_mut().unwrap() ^= 0xff;
        assert_eq!(tree.info_state_of_key(&changed), None);
        assert_eq!(tree.info_state_of_key(&[]), None);
        let ranges = (0..tree.seats()).map(|seat| tree.info_states_of(Seat::new(seat)).len());
        assert_eq!(ranges.sum::<usize>(), states);
        let decision = |node| matches!(tree.kind(node), NodeKind::Decision(_));
        let nodes = 0..u32::try_from(tree.node_count()).unwrap();
        assert_eq!(nodes.filter(|&node| decision(node)).count(), listed);
    }
}

/// Essential: a decision by several seats and a tree too large are refused.
/// The other two refusals and the boundaries are merged in.
#[test]
fn refusals_say_what_happened() {
    let variant = kuhn().default_variant();
    let (game, most) = (
        SmallPoker::new(&variant),
        usize::try_from(u32::MAX).unwrap(),
    );
    assert_eq!(build(&game, &variant, 58).unwrap().node_count(), 58);
    assert_eq!(build(&game, &variant, most).unwrap().node_count(), 58);
    // A seat beyond the last is an error, not a quiet None (task 12).
    let tree = build(&game, &variant, LIMIT).unwrap();
    let beyond = catch_unwind(|| tree.info_state_index(2, Seat::new(2)));
    assert!(beyond.is_err(), "seat 2 of 2 seats");
    let seats = |list: [usize; 2]| list.map(Seat::new).into_iter().collect();
    for (built, error, text) in [
        (
            build(&game, &variant, 57),
            TreeError::TooLarge { max_nodes: 57 },
            "the tree has more than 57 nodes; pass a larger max_nodes",
        ),
        (
            build(&game, &variant, most + 1),
            TreeError::LimitTooHigh {
                max_nodes: most + 1,
            },
            "max_nodes 4294967296 is above 4294967295, the most nodes a NodeId can number",
        ),
        (
            build(&Faulty::new(Fault::BothDecide), &variant, LIMIT),
            TreeError::SeveralDecide {
                seats: seats([0, 1]),
            },
            "seats 0 and 1 decide at once, which a tree does not support yet",
        ),
    ] {
        assert_eq!(built.as_ref().unwrap_err(), &error);
        assert_eq!(error.to_string(), text);
    }
    let seats = [0, 2, 3].map(Seat::new).into_iter().collect();
    let text = "seats 0, 2 and 3 decide at once, which a tree does not support yet";
    assert_eq!(TreeError::SeveralDecide { seats }.to_string(), text);
    let built = TreeHandle::build(&game, variant.clone(), metadata(&variant), &[1], LIMIT);
    let Err(TreeError::CarriedIn(error)) = built else {
        panic!("{built:?}")
    };
    assert_eq!(
        TreeError::CarriedIn(error.clone()).to_string(),
        error.to_string()
    );
}

/// Essential: `undo` must restore every state, and chance must offer something.
/// Merged in: the other promises of a game, and metadata of another game.
#[test]
fn a_game_that_breaks_a_promise_is_stopped() {
    let variant = kuhn().default_variant();
    assert!(build(&Faulty::new(Fault::Nothing), &variant, LIMIT).is_ok());
    for (fault, words) in [
        (Fault::UndoForgets, "undo after Seat(Seat(1)) Action(1)"),
        (
            Fault::RefusesSeats,
            "refused Seat(Seat(0)) Action(1), which it offered",
        ),
        (Fault::WeightZero, "outcome Action(0) has weight 0"),
        (Fault::NoAction, "nothing can happen: Decision(Seat(0))"),
        (Fault::NoOutcome, "nothing can happen: Chance"),
        (Fault::MaskChanges, "one key, two sets of legal actions"),
        (Fault::OtherSeats, "metadata of another game"),
    ] {
        let faulty = Faulty::new(fault);
        let panic = catch_unwind(AssertUnwindSafe(|| build(&faulty, &variant, LIMIT)));
        let panic = panic.expect_err("a panic");
        let text = panic.downcast_ref::<String>().map(String::as_str);
        let text = text
            .or_else(|| panic.downcast_ref::<&str>().copied())
            .unwrap();
        assert!(text.contains(words), "{fault:?}: {text}");
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Fault {
    Nothing,
    /// Seat 1 owes a decision whenever seat 0 does.
    BothDecide,
    UndoForgets,
    RefusesSeats,
    /// The first outcome of every chance node.
    WeightZero,
    NoAction,
    /// The lowest action is left out of the first mask only. Each key of Kuhn
    /// poker has two nodes, so the second gets another mask.
    MaskChanges,
    /// One seat more than the metadata.
    OtherSeats,
    /// Outcomes in reverse order, the i-th with its weight times i + 1.
    Reordered,
    NoOutcome,
}

/// Kuhn poker with one fault.
struct Faulty {
    game: SmallPoker,
    fault: Fault,
    masks: AtomicUsize,
}

impl Faulty {
    fn new(fault: Fault) -> Faulty {
        let (game, masks) = (
            SmallPoker::new(&kuhn().default_variant()),
            AtomicUsize::new(0),
        );
        Faulty { game, fault, masks }
    }
}

impl Game for Faulty {
    type State = State;
    type Undo = State;

    fn deck(&self) -> &Deck {
        self.game.deck()
    }
    fn seats(&self) -> usize {
        self.game.seats() + usize::from(self.fault == Fault::OtherSeats)
    }
    fn action_count(&self) -> usize {
        self.game.action_count()
    }
    fn names(&self) -> &Names {
        self.game.names()
    }
    fn start(&self, carried: &[i64]) -> Result<State, CarriedInError> {
        self.game.start(carried)
    }
    fn node(&self, state: &State) -> Node {
        match (self.fault, self.game.node(state)) {
            (Fault::BothDecide, Node::Decision(_)) => {
                Node::Decision([0, 1].map(Seat::new).into_iter().collect())
            }
            (_, node) => node,
        }
    }
    fn outcomes(&self, state: &State, mut each: impl FnMut(Action, u32)) {
        let mut all = vec![];
        self.game
            .outcomes(state, |action, weight| all.push((action, weight)));
        if self.fault == Fault::Reordered {
            all.reverse();
        }
        for (i, (action, weight)) in (1..).zip(all) {
            match self.fault {
                Fault::WeightZero if i == 1 => each(action, 0),
                Fault::Reordered => each(action, weight * i),
                Fault::NoOutcome => {}
                _ => each(action, weight),
            }
        }
    }
    fn apply(&self, state: &mut State, by: Actor, action: Action) -> Result<State, Illegal> {
        if self.fault == Fault::RefusesSeats && by != Actor::Chance {
            return Err(Illegal { by, action });
        }
        self.game.apply(state, by, action)
    }
    fn undo(&self, state: &mut State, undo: State) {
        if self.fault != Fault::UndoForgets {
            self.game.undo(state, undo);
        }
    }
    fn returns(&self, state: &State, out: &mut [i64]) {
        self.game.returns(state, out);
    }
    fn view(&self, state: &State, viewer: Viewer, out: &mut ViewWriter<'_>) {
        self.game.view(state, viewer, out);
    }
    fn facts(&self, known: &Knowledge, out: &mut Vec<i64>) {
        self.game.facts(known, out);
    }
    fn mask(&self, view: &SeatView, out: &mut Mask) {
        if self.fault != Fault::NoAction {
            self.game.mask(view, out);
        }
        if self.fault == Fault::MaskChanges && self.masks.fetch_add(1, Ordering::Relaxed) == 0 {
            let kept: Vec<_> = out.iter().collect();
            out.reset(out.len());
            kept[1..].iter().for_each(|&action| out.insert(action));
        }
    }
    fn action_name(&self, by: Actor, action: Action, out: &mut String) {
        self.game.action_name(by, action, out);
    }
}
