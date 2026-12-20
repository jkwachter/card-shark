use cardshark_core::cards::{CardType, Deck};
use cardshark_core::game::{
    Action, Actor, CarriedInError, Game, Illegal, Mask, Names, Node, Place, Seat,
};
use cardshark_core::variant::Variant;
use cardshark_core::view::{EventHead, EventKind, Knowledge, SeatView, ViewWriter, Viewer};

use super::betting::{Betting, Move};
use super::{deck, metadata, Stakes};

/// Enough for two rounds of four moves.
const MOST_MOVES: usize = 8;

const STOCK: usize = 2;
pub(super) const BOARD: usize = 3;

pub(super) const MOVE: EventKind = EventKind::Named(0);
const SHOWDOWN: EventKind = EventKind::Named(1);

/// The rules of Kuhn poker or Leduc hold'em.
///
/// Actions of the seats are 0 fold, 1 check, 2 call, 3 bet, 4 raise. Actions of
/// chance are card types: one card for each seat, in seat order, then the open
/// card before the second round.
#[derive(Debug)]
pub struct SmallPoker {
    deck: Deck,
    stakes: Stakes,
    names: Names,
    /// The rank of each card type, as a number that rises with its strength.
    ranks: Vec<usize>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct State {
    hands: [Option<CardType>; 2],
    /// The open card.
    board: Option<CardType>,
    betting: Betting,
    moves: [Option<Move>; MOST_MOVES],
}

impl SmallPoker {
    /// # Panics
    /// If the variant belongs to another game than [`kuhn`](super::kuhn) and
    /// [`leduc`](super::leduc).
    pub fn new(variant: &Variant) -> SmallPoker {
        let facts = metadata(variant);
        assert!(
            facts.seats == 2 && facts.most_decisions <= MOST_MOVES,
            "{variant:?} is too large"
        );
        let (deck, stakes) = (deck(variant), Stakes::of(variant));
        let text = |words: &[&str]| words.iter().map(|&word| word.to_owned()).collect();
        let places = ["hand of seat 0", "hand of seat 1", "stock", "board"];
        let used = if stakes.rounds.len() > 1 { 4 } else { 3 };
        let rank = deck.attribute_named("rank").expect("every card has one");
        let rank = |card| deck.value(card, rank).expect("every card has one").index();
        SmallPoker {
            ranks: deck.card_types().map(rank).collect(),
            deck,
            stakes,
            names: Names {
                places: text(&places[..used]),
                events: text(&["move", "showdown"]),
                facts: text(&["paid by seat 0", "paid by seat 1", "raises left"]),
                carried_in: vec![],
            },
        }
    }

    pub(super) fn stakes(&self) -> &Stakes {
        &self.stakes
    }

    /// How many of this card are still in the stock.
    fn left(&self, state: &State, card: CardType) -> usize {
        let dealt = state.hands.iter().chain([&state.board]);
        self.deck.copies(card) - dealt.filter(|&&dealt| dealt == Some(card)).count()
    }

    /// Compares by tuple: a pair with the open card beats any other hand, then
    /// the higher rank wins.
    fn strength(&self, hand: CardType, board: Option<CardType>) -> (bool, usize) {
        let rank = |card: CardType| self.ranks[card.index()];
        (Some(rank(hand)) == board.map(rank), rank(hand))
    }
}

impl State {
    fn moves(&self) -> impl Iterator<Item = Move> + '_ {
        self.moves.iter().map_while(|&made| made)
    }

    /// Whether both seats show their cards.
    fn showdown(&self) -> bool {
        self.betting.over && self.betting.folded.is_none()
    }
}

impl Game for SmallPoker {
    type State = State;
    type Undo = State;

    fn deck(&self) -> &Deck {
        &self.deck
    }

    fn seats(&self) -> usize {
        2
    }

    fn action_count(&self) -> usize {
        Move::ALL.len()
    }

    fn names(&self) -> &Names {
        &self.names
    }

    fn start(&self, carried: &[i64]) -> Result<State, CarriedInError> {
        if !carried.is_empty() {
            return Err(CarriedInError("no numbers are carried in".into()));
        }
        Ok(State {
            hands: [None; 2],
            board: None,
            betting: Betting::new(&self.stakes),
            moves: [None; MOST_MOVES],
        })
    }

    fn node(&self, state: &State) -> Node {
        let Betting {
            over, round, turn, ..
        } = state.betting;
        if over {
            Node::Terminal
        } else if state.hands.contains(&None) || (round > 0 && state.board.is_none()) {
            Node::Chance
        } else {
            Node::Decision(Seat::new(turn).into())
        }
    }

    fn outcomes(&self, state: &State, mut each: impl FnMut(Action, u32)) {
        for card in self.deck.card_types() {
            let left = self.left(state, card);
            if left > 0 {
                let weight = u32::try_from(left).expect("a small deck");
                each(Action::card(card), weight);
            }
        }
    }

    fn apply(&self, state: &mut State, by: Actor, action: Action) -> Result<State, Illegal> {
        let before = *state;
        match (by, self.node(state)) {
            (Actor::Chance, Node::Chance) => {
                let card = self.deck.card_type(action.index());
                let card = card.filter(|&card| self.left(state, card) > 0);
                let place = match state.hands.iter().position(Option::is_none) {
                    Some(seat) => &mut state.hands[seat],
                    None => &mut state.board,
                };
                if card.is_some() {
                    *place = card;
                    return Ok(before);
                }
            }
            (Actor::Seat(seat), Node::Decision(seats)) if seats.contains(seat) => {
                let made = Move::from_action(action);
                if let Some(made) = made.filter(|&m| state.betting.allows(m, &self.stakes)) {
                    let count = state.moves().count();
                    state.moves[count] = Some(made);
                    state.betting.make(made, &self.stakes);
                    return Ok(before);
                }
            }
            _ => {}
        }
        Err(Illegal { by, action })
    }

    fn undo(&self, state: &mut State, undo: State) {
        *state = undo;
    }

    /// # Panics
    /// If the deal is not over.
    fn returns(&self, state: &State, out: &mut [i64]) {
        let Betting {
            over, folded, paid, ..
        } = state.betting;
        assert!(over, "the deal is not over");
        let winner = match folded {
            Some(seat) => Some(1 - seat),
            None => {
                let [first, second] = state
                    .hands
                    .map(|hand| self.strength(hand.expect("it was dealt"), state.board));
                (first != second).then_some(usize::from(second > first))
            }
        };
        out.copy_from_slice(&[0, 0]);
        if let Some(winner) = winner {
            let lost = paid[1 - winner];
            out[winner] = lost;
            out[1 - winner] = -lost;
        }
    }

    fn view(&self, state: &State, viewer: Viewer, out: &mut ViewWriter<'_>) {
        let own = |seat| viewer == Viewer::Seat(Seat::new(seat));
        for (seat, hand) in state.hands.into_iter().enumerate() {
            let shown = hand.filter(|_| own(seat) || state.showdown());
            let hidden = usize::from(hand.is_some() && shown.is_none());
            out.place(Place::new(seat), shown, hidden);
        }
        let dealt = state.hands.iter().chain([&state.board]).flatten().count();
        out.place(Place::new(STOCK), [], self.deck.card_count() - dealt);
        if self.names.places.len() > BOARD {
            out.place(Place::new(BOARD), state.board, 0);
        }

        for (seat, hand) in state.hands.into_iter().enumerate() {
            let shown = hand.filter(|_| own(seat));
            let hidden = usize::from(hand.is_some() && shown.is_none());
            out.dealt(Place::new(seat), shown, hidden);
        }
        let mut betting = Betting::new(&self.stakes);
        for made in state.moves() {
            let (seat, round) = (Seat::new(betting.turn), betting.round);
            let head = EventHead {
                decided_by: Some(seat),
                action: Some(made.action()),
                ..EventHead::new(MOVE)
            };
            out.event(head, [], 0);
            betting.make(made, &self.stakes);
            if betting.round > round {
                out.dealt(Place::new(BOARD), state.board, 0);
            }
        }
        if state.showdown() {
            for (seat, hand) in state.hands.into_iter().enumerate() {
                let head = EventHead {
                    from: Some(Place::new(seat)),
                    ..EventHead::new(SHOWDOWN)
                };
                out.event(head, hand, 0);
            }
        }
    }

    fn facts(&self, known: &Knowledge, out: &mut Vec<i64>) {
        let mut betting = Betting::new(&self.stakes);
        for event in known.events().filter(|event| event.head.kind == MOVE) {
            let made = event.head.action.and_then(Move::from_action);
            betting.make(made.expect("every move is public"), &self.stakes);
        }
        out.extend(betting.paid);
        out.push(betting.raises_left(&self.stakes));
    }

    fn mask(&self, view: &SeatView, out: &mut Mask) {
        let &[first, second, raises_left] = view.knowledge().facts() else {
            panic!("a view of another game");
        };
        let legal = |made: &Move| made.allowed(first != second, raises_left > 0);
        let moves = Move::ALL.into_iter().filter(legal);
        moves.for_each(|made| out.insert(made.action()));
    }

    fn action_name(&self, by: Actor, action: Action, out: &mut String) {
        let name = match by {
            Actor::Seat(_) => Move::from_action(action).map(Move::name),
            Actor::Chance => {
                let card = self.deck.card_type(action.index());
                card.map(|card| self.deck.label(card).name())
            }
        };
        out.push_str(name.unwrap_or("no such action"));
    }
}
