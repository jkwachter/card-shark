//! One seat gets one card and says "go on". On request, the game makes trouble
//! when the card is a jack.

use cardshark_core::cards::{CardType, Deck};
use cardshark_core::game::*;
use cardshark_core::view::{SeatView, ViewWriter, Viewer};
use cardshark_games::decks::kuhn_3;

#[derive(Clone, Copy, PartialEq)]
pub enum Trouble {
    None,
    /// As a natural in Blackjack does.
    JackEndsTheDeal,
    JackRefusesWhatTheMaskAllows,
}

pub struct Tiny {
    deck: Deck,
    names: Names,
    trouble: Trouble,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct State {
    card: Option<CardType>,
    over: bool,
}

impl Tiny {
    pub fn new(trouble: Trouble) -> Tiny {
        Tiny {
            deck: kuhn_3(),
            names: Names {
                places: vec!["hand".to_owned(), "stock".to_owned()],
                ..Names::default()
            },
            trouble,
        }
    }

    fn troubled(&self, state: &State, trouble: Trouble) -> bool {
        self.trouble == trouble && state.card.is_some_and(|card| card.index() == 0)
    }
}

impl Game for Tiny {
    type State = State;
    type Undo = State;

    fn deck(&self) -> &Deck {
        &self.deck
    }
    fn seats(&self) -> usize {
        1
    }
    fn action_count(&self) -> usize {
        1
    }
    fn names(&self) -> &Names {
        &self.names
    }
    fn start(&self, _: &[i64]) -> Result<State, CarriedInError> {
        Ok(State {
            card: None,
            over: false,
        })
    }
    fn node(&self, state: &State) -> Node {
        if state.card.is_none() {
            Node::Chance
        } else if state.over || self.troubled(state, Trouble::JackEndsTheDeal) {
            Node::Terminal
        } else {
            Node::Decision(Seat::new(0).into())
        }
    }
    fn outcomes(&self, _: &State, mut each: impl FnMut(Action, u32)) {
        let cards = self.deck.card_types();
        cards.for_each(|card| each(Action::card(card), 1));
    }
    fn apply(&self, state: &mut State, by: Actor, action: Action) -> Result<State, Illegal> {
        let before = *state;
        if by == Actor::Chance {
            state.card = self.deck.card_type(action.index());
        } else if self.troubled(state, Trouble::JackRefusesWhatTheMaskAllows) {
            return Err(Illegal { by, action });
        } else {
            state.over = true;
        }
        Ok(before)
    }
    fn undo(&self, state: &mut State, undo: State) {
        *state = undo;
    }
    fn returns(&self, _: &State, out: &mut [i64]) {
        out.fill(1);
    }
    fn view(&self, state: &State, _: Viewer, out: &mut ViewWriter<'_>) {
        out.place(Place::new(0), state.card, 0);
        out.place(Place::new(1), [], 3 - usize::from(state.card.is_some()));
        out.dealt(Place::new(0), state.card, 0);
    }
    fn mask(&self, _: &SeatView, out: &mut Mask) {
        out.insert(Action::new(0));
    }
    fn action_name(&self, _: Actor, _: Action, out: &mut String) {
        out.push_str("go on");
    }
}
