//! The flat tree of a game (FR-3.6) on Kuhn poker, three-player Kuhn poker and
//! Leduc hold'em: every node is compared with the game itself, by a walk of its
//! own that does not use the tree's build. Then the refusals, and the promises
//! of a game that the build checks.

use std::any::Any;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicUsize, Ordering};

use cardshark_core::cards::Deck;
use cardshark_core::game::*;
use cardshark_core::tree::{NodeId, NodeKind, TreeError, TreeHandle};
use cardshark_core::variant::{Value, Variant};
use cardshark_core::view::{Knowledge, SeatView, ViewWriter, Viewer};
use cardshark_games::small_poker::{kuhn, leduc, metadata, SmallPoker, State};

const LIMIT: usize = 1_000_000;

/// Each game with its numbers of nodes and of information states. Derived from
/// the counts tested in iteration 02: Kuhn has 1 + 3 + 6 chance nodes and 6
/// deals of 9 nodes each; three-player Kuhn has 48 information sets (Szafron,
/// Gibson and Sturtevant 2013, section 2); Leduc 936 (Southey et al. 2005).
fn games() -> [(Variant, usize, usize); 3] {
    let three = [("players", Value::Number(3)), ("ranks", Value::Number(4))];
    let three = kuhn().variant(&three).unwrap();
    [
        (kuhn().default_variant(), 58, 12),
        (three, 617, 48),
        (leduc().default_variant(), 9_457, 936),
    ]
}

fn build<G: Game>(game: &G, variant: &Variant, max_nodes: usize) -> Result<TreeHandle, TreeError> {
    TreeHandle::build(game, variant.clone(), metadata(variant), &[], max_nodes)
}

fn at(number: u32) -> usize {
    usize::try_from(number).unwrap()
}

#[test]
fn every_node_is_what_the_game_says() {
    for (variant, nodes, states) in games() {
        let game = SmallPoker::new(&variant);
        let tree = build(&game, &variant, LIMIT).unwrap();
        let name = variant.game();
        assert_eq!(
            (tree.node_count(), tree.info_state_count()),
            (nodes, states),
            "{name}"
        );
        assert_eq!(
            (tree.variant(), tree.metadata()),
            (&variant, &metadata(&variant))
        );
        assert_eq!(
            (tree.seats(), tree.action_count()),
            (game.seats(), game.action_count())
        );
        let mut next = 0;
        agree(&game, &tree, &mut game.start(&[]).unwrap(), 0, &mut next);
        assert_eq!(
            at(next),
            tree.node_count(),
            "{name}: every node is reached once"
        );
    }
}

/// Visits the game and the tree together. `next` is the number that pre-order
/// gives the next node.
fn agree<G: Game>(game: &G, tree: &TreeHandle, state: &mut G::State, node: NodeId, next: &mut u32) {
    assert_eq!(node, *next, "pre-order");
    *next += 1;
    let (actions, children) = (tree.actions(node), tree.children(node));
    assert_eq!(actions.len(), children.len());
    let seats = (0..game.seats()).map(Seat::new);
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
            assert_eq!(
                actions.iter().copied().zip(weights).collect::<Vec<_>>(),
                outcomes
            );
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
            assert!(tree.weights(node).is_empty() && tree.total_weight(node) == 0);
            Actor::Seat(seat)
        }
        (truth, kind) => panic!("node {node} is {kind:?}, but the game says {truth:?}"),
    };
    for other in seats.filter(|&other| by != Actor::Seat(other)) {
        assert_eq!(tree.info_state_index(node, other), None);
    }
    for (&action, &child) in actions.iter().zip(children) {
        let mut after = *state;
        game.apply(&mut after, by, action).unwrap();
        agree(game, tree, &mut after, child, next);
    }
}

#[test]
fn indices_follow_the_keys_and_do_not_change() {
    for (variant, _, states) in games() {
        let game = SmallPoker::new(&variant);
        let tree = build(&game, &variant, LIMIT).unwrap();
        assert_eq!(
            build(&game, &variant, LIMIT).unwrap(),
            tree,
            "a second build"
        );
        let count = u32::try_from(states).unwrap();
        for index in 0..count {
            let key = tree.info_state_key(index);
            assert_eq!(tree.info_state_of_key(key), Some(index));
            if index > 0 {
                assert!(
                    tree.info_state_key(index - 1) < key,
                    "sorted, and no key twice"
                );
            }
            let nodes = tree.info_state_nodes(index);
            assert!(nodes.windows(2).all(|pair| pair[0] < pair[1]), "pre-order");
            let seat = tree.info_state_seat(index);
            assert!(nodes
                .iter()
                .all(|&node| tree.info_state_index(node, seat) == Some(index)));
            let (mut longer, mut changed) = (key.to_vec(), key.to_vec());
            longer.push(0);
            *changed.last_mut().unwrap() ^= 0xff;
            assert_eq!(tree.info_state_of_key(&longer), None);
            assert_eq!(tree.info_state_of_key(&changed), None);
        }
        assert_eq!(tree.info_state_of_key(&[]), None);
        // Every decision node belongs to exactly one information state.
        let listed: usize = (0..count).map(|i| tree.info_state_nodes(i).len()).sum();
        let decisions = (0..tree.node_count()).filter(|&node| {
            matches!(
                tree.kind(u32::try_from(node).unwrap()),
                NodeKind::Decision(_)
            )
        });
        assert_eq!(listed, decisions.count());
        // The seats' ranges follow each other and cover every index.
        let mut start = 0;
        for seat in (0..tree.seats()).map(Seat::new) {
            let range = tree.info_states_of(seat);
            assert_eq!(range.start, start);
            assert!(range
                .clone()
                .all(|index| tree.info_state_seat(index) == seat));
            start = range.end;
        }
        assert_eq!(start, count);
    }
}

#[test]
fn chance_weights_give_exact_probabilities() {
    let variant = leduc().default_variant();
    let tree = build(&SmallPoker::new(&variant), &variant, LIMIT).unwrap();
    assert_eq!((tree.kind(0), tree.total_weight(0)), (NodeKind::Chance, 6));
    // The probabilities of all ends sum to exactly 1, in whole numbers: each
    // end gets the product of its weights over the product of the totals.
    fn mass(tree: &TreeHandle, node: NodeId) -> (u128, u128) {
        let (children, weights) = (tree.children(node), tree.weights(node));
        match tree.kind(node) {
            NodeKind::Terminal => (1, 1),
            NodeKind::Chance => children.iter().zip(weights).fold((0, 1), |sum, (&c, &w)| {
                let (part, whole) = mass(tree, c);
                add(
                    sum,
                    (
                        part * u128::from(w),
                        whole * u128::from(tree.total_weight(node)),
                    ),
                )
            }),
            // One way on is enough: decisions are not chance.
            NodeKind::Decision(_) => mass(tree, children[0]),
        }
    }
    fn add((a, b): (u128, u128), (c, d): (u128, u128)) -> (u128, u128) {
        if b == d {
            (a + c, b)
        } else {
            (a * d + c * b, b * d)
        }
    }
    let (part, whole) = mass(&tree, 0);
    assert_eq!(part, whole);
}

#[test]
fn refusals_say_what_happened() {
    let variant = kuhn().default_variant();
    let game = SmallPoker::new(&variant);
    assert_eq!(build(&game, &variant, 58).unwrap().node_count(), 58);
    let error = build(&game, &variant, 57).unwrap_err();
    assert_eq!(error, TreeError::TooLarge { max_nodes: 57 });
    let text = "the tree has more than 57 nodes; pass a larger max_nodes";
    assert_eq!(error.to_string(), text);

    let most = usize::try_from(u32::MAX).unwrap();
    assert_eq!(build(&game, &variant, most).unwrap().node_count(), 58);
    if let Some(above) = most.checked_add(1) {
        let error = build(&game, &variant, above).unwrap_err();
        assert_eq!(error, TreeError::LimitTooHigh { max_nodes: above });
        let text = "max_nodes 4294967296 is above 4294967295, the most nodes a NodeId can number";
        assert_eq!(error.to_string(), text);
    }

    let carried = TreeHandle::build(&game, variant.clone(), metadata(&variant), &[1], LIMIT);
    let Err(TreeError::CarriedIn(error)) = carried else {
        panic!("{carried:?}");
    };
    assert_eq!(
        TreeError::CarriedIn(error.clone()).to_string(),
        error.to_string()
    );

    let faulty = Faulty::new(Fault::BothDecide);
    let error = build(&faulty, &variant, LIMIT).unwrap_err();
    let seats: SeatSet = [0, 1].map(Seat::new).into_iter().collect();
    assert_eq!(error, TreeError::SeveralDecide { seats });
    let text = "seats 0 and 1 decide at once, which a tree does not support yet";
    assert_eq!(error.to_string(), text);
    let seats = [0, 2, 3].map(Seat::new).into_iter().collect();
    let text = "seats 0, 2 and 3 decide at once, which a tree does not support yet";
    assert_eq!(TreeError::SeveralDecide { seats }.to_string(), text);
}

#[test]
#[should_panic(expected = "metadata of another game")]
fn metadata_of_another_game_is_refused() {
    let variant = kuhn().default_variant();
    let three = [("players", Value::Number(3)), ("ranks", Value::Number(4))];
    let three = metadata(&kuhn().variant(&three).unwrap());
    let _ = TreeHandle::build(&SmallPoker::new(&variant), variant, three, &[], LIMIT);
}

/// Each broken promise stops the build, with words that say which.
#[test]
fn a_game_that_breaks_a_promise_is_stopped() {
    let variant = kuhn().default_variant();
    assert!(build(&Faulty::new(Fault::Nothing), &variant, LIMIT).is_ok());
    for (fault, words) in [
        (
            Fault::RefusesSeats,
            "the game refused Seat(Seat(0)) Action(1), which it offered",
        ),
        (Fault::UndoForgets, "undo after Seat(Seat(1)) Action(1)"),
        (Fault::WeightZero, "outcome Action(0) has weight 0"),
        (Fault::NoAction, "nothing can happen: Decision(Seat(0))"),
        (Fault::MaskChanges, "one key, two sets of legal actions"),
    ] {
        let faulty = Faulty::new(fault);
        let stopped = catch_unwind(AssertUnwindSafe(|| build(&faulty, &variant, LIMIT)));
        let text = message(stopped.expect_err("a panic"));
        assert!(text.contains(words), "{fault:?}: {text}");
    }
}

fn message(panic: Box<dyn Any + Send>) -> String {
    match panic.downcast::<String>() {
        Ok(text) => *text,
        Err(panic) => (*panic.downcast::<&str>().unwrap()).to_owned(),
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Fault {
    Nothing,
    /// Seat 1 owes a decision whenever seat 0 does.
    BothDecide,
    RefusesSeats,
    UndoForgets,
    /// The first outcome of every chance node.
    WeightZero,
    NoAction,
    /// The highest action is left out of the first mask only. Each key of
    /// Kuhn poker has two nodes, so the second gets another mask.
    MaskChanges,
}

/// Kuhn poker with one fault.
struct Faulty {
    game: SmallPoker,
    fault: Fault,
    masks: AtomicUsize,
}

impl Faulty {
    fn new(fault: Fault) -> Faulty {
        let game = SmallPoker::new(&kuhn().default_variant());
        let masks = AtomicUsize::new(0);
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
        self.game.seats()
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
    fn plays_from(&self, state: &State, seat: Seat) -> Place {
        self.game.plays_from(state, seat)
    }
    fn outcomes(&self, state: &State, mut each: impl FnMut(Action, u32)) {
        let mut first = self.fault == Fault::WeightZero;
        self.game.outcomes(state, |action, weight| {
            each(action, if first { 0 } else { weight });
            first = false;
        });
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
        if self.fault == Fault::NoAction {
            return;
        }
        self.game.mask(view, out);
        let first = self.masks.fetch_add(1, Ordering::Relaxed) == 0;
        if self.fault == Fault::MaskChanges && first {
            let kept: Vec<_> = out.iter().collect();
            out.reset(out.len());
            kept[..kept.len() - 1]
                .iter()
                .for_each(|&action| out.insert(action));
        }
    }
    fn action_name(&self, by: Actor, action: Action, out: &mut String) {
        self.game.action_name(by, action, out);
    }
}
