//! Test games and the walk in 9a's form, shared by the test program
//! `all` and the unit tests in `src`.
#![allow(dead_code, reason = "the unit tests in src use only a part")]

use std::collections::BTreeMap;

use cardshark_core::cards::Deck;
use cardshark_core::game::*;
use cardshark_core::tree::{NodeId, NodeKind, TreeHandle};
use cardshark_core::variant::{Value, Variant};
use cardshark_core::view::{Knowledge, SeatView, ViewWriter, Viewer};
use cardshark_games::small_poker::{kuhn, leduc, metadata, SmallPoker, State};

/// Kuhn whose chance outcomes come in reverse order, the i-th with its weight
/// times i (the Auditor's `Reordered`, AUD-12): our three games weight every
/// outcome 1, so only here can 1 / (number of outcomes) differ from weight / total.
pub struct Weighted(pub SmallPoker);

impl Game for Weighted {
    type State = State;
    type Undo = State;
    fn deck(&self) -> &Deck {
        self.0.deck()
    }
    fn seats(&self) -> usize {
        self.0.seats()
    }
    fn action_count(&self) -> usize {
        self.0.action_count()
    }
    fn names(&self) -> &Names {
        self.0.names()
    }
    fn start(&self, carried: &[i64]) -> Result<State, CarriedInError> {
        self.0.start(carried)
    }
    fn node(&self, state: &State) -> Node {
        self.0.node(state)
    }
    fn outcomes(&self, state: &State, mut each: impl FnMut(Action, u32)) {
        let mut all = vec![];
        self.0
            .outcomes(state, |action, weight| all.push((action, weight)));
        for (i, (action, weight)) in (1..).zip(all.into_iter().rev()) {
            each(action, weight * i);
        }
    }
    fn apply(&self, state: &mut State, by: Actor, action: Action) -> Result<State, Illegal> {
        self.0.apply(state, by, action)
    }
    fn undo(&self, state: &mut State, undo: State) {
        self.0.undo(state, undo);
    }
    fn returns(&self, state: &State, out: &mut [i64]) {
        self.0.returns(state, out);
    }
    fn view(&self, state: &State, viewer: Viewer, out: &mut ViewWriter<'_>) {
        self.0.view(state, viewer, out);
    }
    fn facts(&self, known: &Knowledge, out: &mut Vec<i64>) {
        self.0.facts(known, out);
    }
    fn mask(&self, view: &SeatView, out: &mut Mask) {
        self.0.mask(view, out);
    }
    fn action_name(&self, by: Actor, action: Action, out: &mut String) {
        self.0.action_name(by, action, out);
    }
}

/// The tree of "kuhn", "kuhn3" (three seats, four ranks) or "leduc".
pub fn tree(game: &str) -> TreeHandle {
    let variant: Variant = match game {
        "kuhn3" => kuhn()
            .variant(&[("players", Value::Number(3)), ("ranks", Value::Number(4))])
            .unwrap(),
        "kuhn" => kuhn().default_variant(),
        _ => leduc().default_variant(),
    };
    let game = SmallPoker::new(&variant);
    TreeHandle::build(&game, variant.clone(), metadata(&variant), &[], 1_000_000).unwrap()
}

/// Kuhn with [`Weighted`]'s unequal chance weights.
pub fn weighted() -> TreeHandle {
    let variant = kuhn().default_variant();
    let game = Weighted(SmallPoker::new(&variant));
    TreeHandle::build(&game, variant.clone(), metadata(&variant), &[], 1_000_000).unwrap()
}

/// Our action numbers (fold 0, check 1, call 2, bet 3, raise 4) as 9a's
/// letters (conventions, D1).
pub fn letters(game: &str) -> [char; 5] {
    match game {
        "leduc" => ['f', 'c', 'c', 'r', 'r'],
        "kuhn" => ['p', 'p', 'b', 'b', 'b'],
        _ => ['f', 'k', 'c', 'b', 'b'],
    }
}

/// One game in 9a's form, by walking our tree: terminal histories as
/// "cards|moves" → (chance, returns in chips), and by information state its
/// key "seat|own|board|moves" and its legal letters.
pub struct Walk<'a> {
    tree: &'a TreeHandle,
    codes: Vec<String>,
    letters: [char; 5],
    cards: Vec<String>,
    moves: String,
    pub histories: BTreeMap<String, (f64, Vec<f64>)>,
    pub sets: Vec<(String, String)>,
}

impl Walk<'_> {
    pub fn new<'a>(game: &str, tree: &'a TreeHandle) -> Walk<'a> {
        let deck = SmallPoker::new(tree.variant()).deck().clone();
        let label = |i| deck.label(deck.card_type(i).unwrap()).code();
        // 9a's suit letters: h → a, s → b.
        let code = |i| label(i).replace('h', "a").replace('s', "b");
        let mut walk = Walk {
            tree,
            codes: (0..deck.type_count()).map(code).collect(),
            letters: letters(game),
            cards: Vec::new(),
            moves: String::new(),
            histories: BTreeMap::new(),
            sets: vec![Default::default(); tree.info_state_count()],
        };
        walk.go(0, 1.0);
        walk
    }

    fn go(&mut self, node: NodeId, chance: f64) {
        let t = self.tree;
        let kids = t.children(node).iter().zip(t.actions(node));
        match t.kind(node) {
            NodeKind::Terminal => {
                let scale = f64::from(t.metadata().return_scale);
                let returns = t.returns(node).iter().map(|&r| r as f64 / scale);
                let key = format!("{}|{}", self.cards.join(" "), self.moves);
                let old = self.histories.insert(key, (chance, returns.collect()));
                assert!(old.is_none(), "two terminal histories with one key");
            }
            NodeKind::Chance => {
                let total = t.total_weight(node) as f64;
                for ((&child, action), &weight) in kids.zip(t.weights(node)) {
                    let board = self.cards.len() == t.seats();
                    self.cards.push(self.codes[action.index()].clone());
                    self.moves.extend(board.then_some('/'));
                    self.go(child, chance * f64::from(weight) / total);
                    self.cards.pop();
                    if board {
                        self.moves.pop();
                    }
                }
            }
            NodeKind::Decision(seat) => {
                let index = t.info_state_index(node, seat).unwrap();
                let board = self.cards.get(t.seats()).cloned().unwrap_or_default();
                let (own, moves) = (&self.cards[seat.index()], &self.moves);
                let key = format!("{}|{own}|{board}|{moves}", seat.index() + 1);
                let legal = t.info_state_actions(index).iter();
                let legal = legal.map(|a| self.letters[a.index()]).collect();
                self.sets[index as usize] = (key, legal);
                for (&child, action) in kids {
                    self.moves.push(self.letters[action.index()]);
                    self.go(child, chance);
                    self.moves.pop();
                }
            }
        }
    }
}
