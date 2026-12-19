//! Two seats, three cards each, from a deck in which cards come two or three
//! times. Seats play in turn; the higher card numbers win. On request, the game
//! contains one mistake.

use cardshark_core::cards::{CardType, Deck};
use cardshark_core::game::*;
use cardshark_core::view::{EventHead, EventKind, SeatView, ViewWriter, Viewer};

use crate::invented::invented_deck;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Mistake {
    /// Tells the view that the cards of a hand came one after the other.
    WaveForEachCard,
    /// Shows the first card that was dealt as a public number.
    FirstCardInFact,
    /// Keeps a hand as a set, so one of two equal cards is missing.
    HandAsSet,
    StockNeverShrinks,
    CarriedInNotShown,
    StartsFromAnything,
    MaskTooWide,
    MaskTooNarrow,
    RefusalChangesState,
    UndoForgetsTurn,
    /// Shows dealt cards in their place, but does not report that they came.
    DealNotReported,
    /// Shows a played card in its place, but reports it as hidden.
    PlayReportedHidden,
    SeatSeesOtherHand,
    SpectatorSeesHands,
    /// Gives each kind of card the same chance, however many are left.
    WeightOfOne,
    ReturnsAddUp,
    /// Stops in the middle of showing the cards of seat 0.
    PanicsInView,
}

pub struct EqualCards {
    deck: Deck,
    cards: Vec<CardType>,
    names: Names,
    mistake: Option<Mistake>,
}

/// Keeps the cards in the order in which they were dealt, as games will often
/// do. It must not show.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct State {
    hand_number: i64,
    dealt: [[usize; 3]; 2],
    cards_dealt: usize,
    /// Whether the card at this position of the hand is played.
    gone: [[bool; 3]; 2],
    plays: [usize; 6],
    played: usize,
}

impl EqualCards {
    pub fn new(mistake: Option<Mistake>) -> EqualCards {
        let deck = invented_deck();
        let text = |words: &[&str]| words.iter().map(|&word| word.to_owned()).collect();
        EqualCards {
            cards: deck.card_types().collect(),
            deck,
            names: Names {
                places: text(&["hand 0", "hand 1", "stock", "played"]),
                events: text(&["play"]),
                facts: text(&["cards played"]),
                carried_in: text(&["hand number"]),
            },
            mistake,
        }
    }

    fn has(&self, mistake: Mistake) -> bool {
        self.mistake == Some(mistake)
    }
}

impl State {
    /// How many cards this seat was dealt.
    fn size(&self, seat: usize) -> usize {
        (self.cards_dealt + 1 - seat) / 2
    }

    fn in_hand(&self, seat: usize) -> Vec<usize> {
        let left = |&i: &usize| !self.gone[seat][i];
        (0..self.size(seat))
            .filter(left)
            .map(|i| self.dealt[seat][i])
            .collect()
    }
}

impl Game for EqualCards {
    type State = State;
    type Undo = State;

    fn deck(&self) -> &Deck {
        &self.deck
    }
    fn seats(&self) -> usize {
        2
    }
    fn action_count(&self) -> usize {
        self.cards.len()
    }
    fn names(&self) -> &Names {
        &self.names
    }

    fn start(&self, carried: &[i64]) -> Result<State, CarriedInError> {
        if carried.len() != 1 && !self.has(Mistake::StartsFromAnything) {
            return Err(CarriedInError("needs the number of the hand".into()));
        }
        Ok(State {
            hand_number: carried.first().copied().unwrap_or(0),
            dealt: [[0; 3]; 2],
            cards_dealt: 0,
            gone: [[false; 3]; 2],
            plays: [0; 6],
            played: 0,
        })
    }

    fn node(&self, state: &State) -> Node {
        match (state.cards_dealt, state.played) {
            (0..6, _) => Node::Chance,
            (_, 6) => Node::Terminal,
            (_, played) => Node::Decision(Seat::new(played % 2).into()),
        }
    }

    fn outcomes(&self, state: &State, mut each: impl FnMut(Action, u32)) {
        for &card in &self.cards {
            let dealt =
                (0..state.cards_dealt).filter(|i| state.dealt[i % 2][i / 2] == card.index());
            let left = self.deck.copies(card) - dealt.count();
            if left > 0 {
                let left = if self.has(Mistake::WeightOfOne) {
                    1
                } else {
                    left
                };
                each(Action::card(card), u32::try_from(left).unwrap());
            }
        }
    }

    fn apply(&self, state: &mut State, by: Actor, action: Action) -> Result<State, Illegal> {
        let before = *state;
        match (by, self.node(state)) {
            (Actor::Chance, Node::Chance) => {
                let mut possible = false;
                self.outcomes(state, |outcome, _| possible |= outcome == action);
                if possible {
                    state.dealt[state.cards_dealt % 2][state.cards_dealt / 2] = action.index();
                    state.cards_dealt += 1;
                    return Ok(before);
                }
            }
            (Actor::Seat(seat), Node::Decision(seats)) if seats.contains(seat) => {
                let seat = seat.index();
                let held =
                    |&i: &usize| !state.gone[seat][i] && state.dealt[seat][i] == action.index();
                if let Some(i) = (0..3).find(held) {
                    state.gone[seat][i] = true;
                    state.plays[state.played] = action.index();
                    state.played += 1;
                    return Ok(before);
                }
                if self.has(Mistake::RefusalChangesState) {
                    state.played += 1;
                }
            }
            _ => {}
        }
        Err(Illegal { by, action })
    }

    fn undo(&self, state: &mut State, undo: State) {
        let played = state.played;
        *state = undo;
        if self.has(Mistake::UndoForgetsTurn) {
            state.played = played;
        }
    }

    fn returns(&self, state: &State, out: &mut [i64]) {
        let sum = |seat: usize| state.plays.iter().skip(seat).step_by(2).sum::<usize>();
        let lead = i64::try_from(sum(0)).unwrap() - i64::try_from(sum(1)).unwrap();
        let before = if self.has(Mistake::ReturnsAddUp) {
            out[0]
        } else {
            0
        };
        out.copy_from_slice(&[before + lead, -lead]);
    }

    fn view(&self, state: &State, viewer: Viewer, out: &mut ViewWriter<'_>) {
        let own = |seat: usize| {
            viewer == Viewer::Seat(Seat::new(seat))
                || self.has(Mistake::SeatSeesOtherHand) && viewer == Viewer::Seat(Seat::new(0))
                || self.has(Mistake::SpectatorSeesHands) && viewer == Viewer::Public
        };
        out.carried_in(&[if self.has(Mistake::CarriedInNotShown) {
            0
        } else {
            state.hand_number
        }]);
        for seat in 0..2 {
            let mut hand = state.in_hand(seat);
            if own(seat) {
                if self.has(Mistake::HandAsSet) {
                    hand.sort_unstable();
                    hand.dedup();
                }
                out.place(Place::new(seat), hand.iter().map(|&i| self.cards[i]), 0);
            } else {
                out.place(Place::new(seat), [], hand.len());
            }
        }
        let out_of_stock = if self.has(Mistake::StockNeverShrinks) {
            0
        } else {
            state.cards_dealt
        };
        out.place(Place::new(2), [], self.deck.card_count() - out_of_stock);
        let plays = &state.plays[..state.played];
        out.place(Place::new(3), plays.iter().map(|&i| self.cards[i]), 0);
        // One call for each card, as a game that deals card by card will do it.
        let silent = self.has(Mistake::DealNotReported);
        for i in (0..state.cards_dealt).filter(|_| !silent) {
            let card = self.cards[state.dealt[i % 2][i / 2]];
            let own = own(i % 2);
            out.dealt(Place::new(i % 2), own.then_some(card), usize::from(!own));
            if self.has(Mistake::WaveForEachCard) {
                out.next_wave();
            }
        }
        assert!(!self.has(Mistake::PanicsInView), "planted");
        for (i, &card) in plays.iter().enumerate() {
            if self.has(Mistake::PlayReportedHidden) {
                out.event(EventHead::new(EventKind::Named(0)), [], 1);
                continue;
            }
            let head = EventHead {
                decided_by: Some(Seat::new(i % 2)),
                action: Some(Action::new(card)),
                ..EventHead::new(EventKind::Named(0))
            };
            out.event(head, [self.cards[card]], 0);
        }
        let first = self.has(Mistake::FirstCardInFact);
        out.fact(
            i64::try_from(if first {
                state.dealt[0][0]
            } else {
                plays.len()
            })
            .unwrap(),
        );
    }

    fn mask(&self, view: &SeatView, out: &mut Mask) {
        let Viewer::Seat(seat) = view.knowledge().viewer() else {
            return;
        };
        let mut hand = view.knowledge().place(Place::hand_of(seat)).shown.to_vec();
        if self.has(Mistake::MaskTooWide) {
            hand.clone_from(&self.cards);
        }
        if self.has(Mistake::MaskTooNarrow) && hand.len() > 1 {
            hand.pop();
        }
        hand.into_iter()
            .for_each(|card| out.insert(Action::card(card)));
    }

    fn action_name(&self, _by: Actor, action: Action, out: &mut String) {
        out.push_str(self.deck.label(self.cards[action.index()]).name());
    }
}
