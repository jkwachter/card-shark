//! What one seat knows, and nothing else.
//!
//! A [`SeatView`] has two halves:
//!
//! - [`Knowledge`] is what the seat has learned about the deal. Keys and
//!   observations are made from it.
//! - [`Status`] is how the moment looks: who still has to decide, and the
//!   seat's own choice that the others cannot see yet. It depends on how fast
//!   the others are, so no key and no observation may use it. Functions that
//!   make them receive a [`Knowledge`] and cannot reach the status.
//!
//! **Hidden is not the same as none.** Wherever cards are named, [`CardsSeen`]
//! gives the cards that the viewer knows and the number of those it does not.
//!
//! **Cards that arrive together have no order.** Every list of cards stands in
//! the canonical order of the deck, and equal cards stay side by side. The
//! writer sees to that, so no game has to remember it.

mod key;
mod writer;

use crate::cards::CardType;
use crate::game::{Game, Place, Seat, SeatSet};

pub use key::KEY_VERSION;
pub use writer::{EventHead, ViewWriter};

/// Whose view it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Viewer {
    Seat(Seat),
    /// Somebody who holds no cards and sees what everybody sees.
    Public,
}

/// What a viewer knows about some cards.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CardsSeen<'a> {
    /// The cards it knows, in canonical order.
    pub shown: &'a [CardType],
    /// The number of further cards.
    pub hidden: usize,
}

/// Something that happened, as the viewer saw it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Event<'a> {
    pub head: EventHead,
    pub cards: CardsSeen<'a>,
}

/// What kind of event this is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum EventKind {
    /// Chance gave cards to a place. All that arrived there in one go.
    Dealt,
    /// An event of this game, by its position in
    /// [`Names::events`](crate::game::Names::events). At most 254.
    Named(u8),
}

/// Some cards in a list of cards, and how many the viewer cannot see.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Cards {
    from: usize,
    to: usize,
    hidden: usize,
}

impl Cards {
    fn of(self, list: &[CardType]) -> CardsSeen<'_> {
        CardsSeen {
            shown: &list[self.from..self.to],
            hidden: self.hidden,
        }
    }
}

/// What the viewer has learned about the deal.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Knowledge {
    viewer: Viewer,
    carried_in: Vec<i64>,
    places: Vec<Cards>,
    place_cards: Vec<CardType>,
    events: Vec<(EventHead, Cards)>,
    event_cards: Vec<CardType>,
    facts: Vec<i64>,
    picks: Vec<CardType>,
}

impl Knowledge {
    pub fn viewer(&self) -> Viewer {
        self.viewer
    }

    /// The numbers that the deal started from.
    pub fn carried_in(&self) -> &[i64] {
        &self.carried_in
    }

    /// What lies in a place now.
    pub fn place(&self, place: Place) -> CardsSeen<'_> {
        self.places[place.index()].of(&self.place_cards)
    }

    /// What lies in each place now, in the order of their numbers.
    pub fn places(&self) -> impl ExactSizeIterator<Item = CardsSeen<'_>> + '_ {
        self.places.iter().map(|cards| cards.of(&self.place_cards))
    }

    /// What has happened, oldest first. Events of the viewer alone and public
    /// ones stand in one order.
    pub fn events(&self) -> impl DoubleEndedIterator<Item = Event<'_>> + ExactSizeIterator + '_ {
        self.events.iter().map(|&(head, cards)| Event {
            head,
            cards: cards.of(&self.event_cards),
        })
    }

    /// The numbers that the game computed from everything else here, see
    /// [`Game::facts`]. Empty while it computes them.
    pub fn facts(&self) -> &[i64] {
        &self.facts
    }

    /// The viewer's own picks for a choice of several cards that it has not
    /// finished. In which order it picked them is not recorded.
    pub fn picks(&self) -> &[CardType] {
        &self.picks
    }
}

/// How the moment looks. Not for keys and observations.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Status {
    owing: SeatSet,
    plays_from: Vec<(Seat, Place)>,
    to_choose: usize,
    committed: Vec<CardType>,
}

impl Status {
    /// The seats that still owe a decision.
    pub fn owing(&self) -> SeatSet {
        self.owing
    }

    /// The place this seat plays from, or `None` if it owes no decision.
    pub fn plays_from(&self, seat: Seat) -> Option<Place> {
        let found = self.plays_from.iter().find(|entry| entry.0 == seat);
        found.map(|entry| entry.1)
    }

    /// How many actions the viewer still owes for its present choice. More
    /// than 1 if it picks several cards, and 0 if it owes nothing.
    pub fn to_choose(&self) -> usize {
        self.to_choose
    }

    /// The viewer's own choice that is made, but stays secret until all seats
    /// have chosen.
    pub fn committed(&self) -> &[CardType] {
        &self.committed
    }
}

/// What one viewer knows at one moment. Fill it again for the next moment: it
/// keeps its memory, so that after a few steps nothing is allocated any more.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SeatView {
    knowledge: Knowledge,
    status: Status,
    /// Cards dealt since the last other event. Empty once the view is filled.
    wave: Vec<(Place, CardType)>,
    wave_hidden: Vec<(Place, usize)>,
}

impl Default for SeatView {
    fn default() -> SeatView {
        SeatView::new()
    }
}

impl SeatView {
    /// A view that shows nothing yet.
    pub fn new() -> SeatView {
        SeatView {
            knowledge: Knowledge {
                viewer: Viewer::Public,
                carried_in: Vec::new(),
                places: Vec::new(),
                place_cards: Vec::new(),
                events: Vec::new(),
                event_cards: Vec::new(),
                facts: Vec::new(),
                picks: Vec::new(),
            },
            status: Status {
                owing: SeatSet::EMPTY,
                plays_from: Vec::new(),
                to_choose: 0,
                committed: Vec::new(),
            },
            wave: Vec::new(),
            wave_hidden: Vec::new(),
        }
    }

    /// Replaces the content by what `viewer` knows in this state.
    ///
    /// # Panics
    /// If the game leaves out a place, a fact or a carried-in number.
    pub fn fill<G: Game>(&mut self, game: &G, state: &G::State, viewer: Viewer) {
        writer::fill(self, game, state, viewer);
    }

    pub fn knowledge(&self) -> &Knowledge {
        &self.knowledge
    }

    pub fn status(&self) -> &Status {
        &self.status
    }
}

/// Turns what a seat knows into numbers for a model.
///
/// The public state of a game is the encoding of the view of
/// [`Viewer::Public`].
pub trait Encoder<G: Game>: Send + Sync {
    /// Rises with every change to the meaning of a number.
    fn version(&self) -> u32;
    fn shape(&self) -> &[usize];
    /// Fills `out`, which has as many numbers as the shape says.
    fn encode(&self, game: &G, knowledge: &Knowledge, out: &mut [f32]);
}
