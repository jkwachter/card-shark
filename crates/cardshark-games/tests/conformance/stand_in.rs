//! A small game of my own with the rules of both papers. It shows that the
//! runner accepts a right game and finds the mistake in a wrong one. It is not
//! the engine's game, and nobody should play it.

use cardshark_core::cards::{CardType, Deck};
use cardshark_core::game::*;
use cardshark_core::view::{EventHead, EventKind, SeatView, ViewWriter, Viewer};
use cardshark_games::decks;

const WORDS: [&str; 5] = ["fold", "check", "call", "bet", "raise"];
const FOLD: usize = 0;
const CHECK: usize = 1;
const CALL: usize = 2;
const BET: usize = 3;
const RAISE: usize = 4;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Mistake {
    TiesToFirstSeat,
    AnteOfTwo,
    OneRaiseMore,
    /// Gives the first card of the deck twice the chance.
    UnevenDeal,
    LastSeatOpensRoundTwo,
    FoldAlwaysAccepted,
    RefusalChangesState,
    SeatSeesOtherHand,
    AnybodyMayMove,
    FoldedHandShown,
    HandsNeverShown,
    SuitsNotShown,
    CheckIsCalledCall,
}

pub struct StandIn {
    deck: Deck,
    cards: Vec<CardType>,
    suits: usize,
    /// What a raise adds, for each round.
    raises: &'static [i64],
    most_raises: usize,
    names: Names,
    mistake: Option<Mistake>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct State {
    cards: [usize; 3],
    dealt: usize,
    moves: [usize; 12],
    made: usize,
}

/// What follows from the moves alone.
#[derive(Default)]
struct Table {
    paid: [i64; 2],
    round: usize,
    turn: usize,
    raises: usize,
    made_in_round: usize,
    folded: Option<usize>,
}

impl StandIn {
    pub fn kuhn(mistake: Option<Mistake>) -> StandIn {
        StandIn::new(decks::kuhn_3(), &[1], 1, mistake)
    }

    pub fn leduc(mistake: Option<Mistake>) -> StandIn {
        StandIn::new(decks::leduc_6(), &[2, 4], 2, mistake)
    }

    fn new(deck: Deck, raises: &'static [i64], most: usize, mistake: Option<Mistake>) -> Self {
        let text = |words: &[&str]| words.iter().map(|&word| word.to_owned()).collect();
        StandIn {
            cards: deck.card_types().collect(),
            suits: deck.type_count() / 3,
            deck,
            raises,
            most_raises: most + usize::from(mistake == Some(Mistake::OneRaiseMore)),
            names: Names {
                places: text(&["hand 1", "hand 2", "board", "stock"]),
                events: text(&["bet", "showdown"]),
                ..Names::default()
            },
            mistake,
        }
    }

    fn has(&self, mistake: Mistake) -> bool {
        self.mistake == Some(mistake)
    }

    fn table(&self, moves: impl IntoIterator<Item = usize>) -> Table {
        let mut table = Table {
            paid: [1 + i64::from(self.has(Mistake::AnteOfTwo)); 2],
            ..Table::default()
        };
        for action in moves {
            let seat = table.turn;
            table.turn = 1 - seat;
            table.made_in_round += 1;
            match action {
                FOLD => table.folded = Some(seat),
                CALL => table.paid[seat] = table.paid[1 - seat],
                BET | RAISE => {
                    table.paid[seat] = table.paid[1 - seat] + self.raises[table.round];
                    table.raises += 1;
                }
                _ => {}
            }
            if action == CALL || action == CHECK && table.made_in_round == 2 {
                table.round += 1;
                table.turn = usize::from(self.has(Mistake::LastSeatOpensRoundTwo));
                (table.raises, table.made_in_round) = (0, 0);
            }
        }
        table
    }

    fn table_of(&self, state: &State) -> Table {
        self.table(state.moves[..state.made].iter().copied())
    }

    fn legal(&self, table: &Table) -> Vec<usize> {
        if table.raises == 0 {
            return vec![CHECK, BET];
        }
        let mut legal = vec![FOLD, CALL];
        legal.extend((table.raises < self.most_raises).then_some(RAISE));
        legal
    }
}

impl Game for StandIn {
    type State = State;
    type Undo = State;

    fn deck(&self) -> &Deck {
        &self.deck
    }
    fn seats(&self) -> usize {
        2
    }
    fn action_count(&self) -> usize {
        WORDS.len()
    }
    fn names(&self) -> &Names {
        &self.names
    }

    fn start(&self, _carried: &[i64]) -> Result<State, CarriedInError> {
        Ok(State::default())
    }

    fn node(&self, state: &State) -> Node {
        let table = self.table_of(state);
        if table.folded.is_some() || table.round == self.raises.len() {
            Node::Terminal
        } else if state.dealt < 2 + table.round {
            Node::Chance
        } else {
            Node::Decision(Seat::new(table.turn).into())
        }
    }

    fn outcomes(&self, state: &State, mut each: impl FnMut(Action, u32)) {
        for (i, &card) in self.cards.iter().enumerate() {
            if !state.cards[..state.dealt].contains(&i) {
                let twice = i == 0 && self.has(Mistake::UnevenDeal);
                each(Action::card(card), 1 + u32::from(twice));
            }
        }
    }

    fn apply(&self, state: &mut State, by: Actor, action: Action) -> Result<State, Illegal> {
        let (before, index) = (*state, action.index());
        let allowed = match (by, self.node(state)) {
            (Actor::Chance, Node::Chance) => {
                index < self.cards.len() && !state.cards[..state.dealt].contains(&index)
            }
            (Actor::Seat(seat), Node::Decision(seats))
                if seats.contains(seat) || self.has(Mistake::AnybodyMayMove) =>
            {
                self.legal(&self.table_of(state)).contains(&index)
                    || index == FOLD && self.has(Mistake::FoldAlwaysAccepted)
            }
            _ => false,
        };
        if !allowed {
            state.made += usize::from(self.has(Mistake::RefusalChangesState));
            return Err(Illegal { by, action });
        }
        if by == Actor::Chance {
            state.cards[state.dealt] = index;
            state.dealt += 1;
        } else {
            state.moves[state.made] = index;
            state.made += 1;
        }
        Ok(before)
    }

    fn undo(&self, state: &mut State, undo: State) {
        *state = undo;
    }

    fn returns(&self, state: &State, out: &mut [i64]) {
        let table = self.table_of(state);
        let rank = |card: usize| state.cards[card] / self.suits;
        let strength = |seat| (state.dealt == 3 && rank(seat) == rank(2), rank(seat));
        let loser = match table.folded {
            Some(seat) => seat,
            None if strength(0) != strength(1) => usize::from(strength(0) > strength(1)),
            None if self.has(Mistake::TiesToFirstSeat) => 1,
            None => return out.fill(0),
        };
        out[loser] = -table.paid[loser];
        out[1 - loser] = table.paid[loser];
    }

    fn view(&self, state: &State, viewer: Viewer, out: &mut ViewWriter<'_>) {
        let card = |i: usize| {
            let hidden_suit = self.has(Mistake::SuitsNotShown) && i < 2;
            let suit = if hidden_suit {
                state.cards[i] % self.suits
            } else {
                0
            };
            self.cards[state.cards[i] - suit]
        };
        let table = self.table_of(state);
        let shown = match table.folded {
            Some(_) => self.has(Mistake::FoldedHandShown),
            None => table.round == self.raises.len() && !self.has(Mistake::HandsNeverShown),
        };
        let hand = |seat, shown| {
            let own = shown
                || viewer == Viewer::Seat(Seat::new(seat))
                || self.has(Mistake::SeatSeesOtherHand);
            let dealt = seat < state.dealt;
            (
                (dealt && own).then(|| card(seat)),
                usize::from(dealt && !own),
            )
        };
        for seat in [0, 1] {
            let (place, (open, hidden)) = (Place::new(seat), hand(seat, shown));
            out.place(place, open, hidden);
            let (open, hidden) = hand(seat, false);
            out.dealt(place, open, hidden);
        }
        let mut board = (state.dealt == 3).then(|| card(2));
        out.place(Place::new(2), board, 0);
        out.place(Place::new(3), [], self.cards.len() - state.dealt);
        for made in 0..=state.made {
            let table = self.table(state.moves[..made].iter().copied());
            if table.round == 1 {
                out.dealt(Place::new(2), board.take(), 0);
            }
            if made < state.made {
                let head = EventHead {
                    decided_by: Some(Seat::new(table.turn)),
                    action: Some(Action::new(state.moves[made])),
                    ..EventHead::new(EventKind::Named(0))
                };
                out.event(head, [], 0);
            }
        }
        if shown {
            let hands = [hand(0, true).0, hand(1, true).0];
            let head = EventHead::new(EventKind::Named(1));
            out.event(head, hands.into_iter().flatten(), 0);
        }
    }

    fn mask(&self, view: &SeatView, out: &mut Mask) {
        let actions = view
            .knowledge()
            .events()
            .filter_map(|event| event.head.action);
        let table = self.table(actions.map(Action::index));
        let legal = self.legal(&table).into_iter().map(Action::new);
        legal.for_each(|action| out.insert(action));
    }

    fn action_name(&self, by: Actor, action: Action, out: &mut String) {
        let index = match action.index() {
            CHECK if self.has(Mistake::CheckIsCalledCall) => CALL,
            index => index,
        };
        out.push_str(match by {
            Actor::Chance => self.deck.label(self.cards[index]).name(),
            Actor::Seat(_) => WORDS[index],
        });
    }
}
