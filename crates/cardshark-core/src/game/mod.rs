//! The contract between the rules of a game and everything that uses them.
//!
//! A [`Game`] is the rules under one choice of options. One value serves any
//! number of tables; what changes during play is its [`State`](Game::State).
//!
//! - **Chance is a player.** A game never draws. At a chance node it lists what
//!   can happen, with whole-number weights, and somebody else decides: a random
//!   number, a solver that tries everything, or a test that wants one deal.
//! - **Several seats may have to decide at the same time.** [`Node::Decision`]
//!   therefore names a set of seats.
//! - **Nothing but a [`SeatView`] goes to a player.** Legal actions, keys and
//!   observations are computed from it and not from the state.
//!
//! Every game must pass the checks in [`check`].

pub mod check;
mod play;
mod small;

use std::error::Error;
use std::fmt;

use crate::cards::Deck;
use crate::view::{Encoder, Knowledge, SeatView, ViewWriter, Viewer};

pub use play::{apply_checked, draw_outcome, legal_actions, play, FinishedGame, GameNumber};
pub use play::{IllegalAction, Move};
pub use small::{Action, Mask, Place, Seat, SeatSet};

/// Who applies an action.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Actor {
    Chance,
    Seat(Seat),
}

/// What a state is waiting for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Node {
    Chance,
    /// These seats owe a decision, in any order. Never empty.
    Decision(SeatSet),
    Terminal,
}

/// The rules refused an action. [`apply_checked`] adds what was legal instead.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Illegal {
    pub by: Actor,
    pub action: Action,
}

/// What the numbers in a view stand for, each list in fixed order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Names {
    /// The places where cards can lie. The hands of the seats come first, in
    /// seat order; then, for example, a stock or a discard pile. Every card of
    /// the deck lies in one of them at any time.
    pub places: Vec<String>,
    /// The kinds of event of this game, apart from dealing.
    pub events: Vec<String>,
    /// Numbers that follow from the events, such as the size of a pot. See
    /// [`Game::facts`].
    pub facts: Vec<String>,
    /// What a match brings into a deal, such as scores. Often nothing.
    pub carried_in: Vec<String>,
}

/// A deal cannot start from the numbers that were carried in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CarriedInError(pub String);

impl fmt::Display for CarriedInError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl Error for CarriedInError {}

/// The rules of one game under one choice of options.
pub trait Game: Send + Sync + 'static {
    /// The whole truth about one deal, hidden cards included. Plain data of
    /// fixed size, so that a copy is cheap. It holds no random numbers and no
    /// order of cards that nobody has seen.
    type State: Copy + PartialEq + fmt::Debug + Send;
    /// What [`undo`](Game::undo) needs. A whole state is a fine choice if it is
    /// small.
    type Undo: Copy;

    fn deck(&self) -> &Deck;
    fn seats(&self) -> usize;
    /// The number of different actions a seat can ever take. It does not change
    /// from state to state.
    fn action_count(&self) -> usize;
    fn names(&self) -> &Names;

    /// The state before anything was dealt. `carried` holds one number for each
    /// name in [`Names::carried_in`]; anything else is an error.
    ///
    /// These numbers are public: every view shows them all. So nothing can
    /// influence a deal unseen. If hands share something secret, such as the
    /// rest of a shoe, they belong into one state.
    fn start(&self, carried: &[i64]) -> Result<Self::State, CarriedInError>;

    fn node(&self, state: &Self::State) -> Node;

    /// The place whose cards this seat plays now, if it owes a decision. It
    /// differs from the seat's own hand where one player moves for another.
    fn plays_from(&self, _state: &Self::State, seat: Seat) -> Place {
        Place::hand_of(seat)
    }

    /// Lists every outcome of a chance node once, with a weight of at least 1
    /// that says how likely it is. Cards are dealt one at a time: the action is
    /// [`Action::card`], the weight is the number of copies left, and the order
    /// is the canonical order of the deck.
    fn outcomes(&self, state: &Self::State, each: impl FnMut(Action, u32));

    /// Carries out one action, also one of chance. If the rules do not allow
    /// it, the state stays exactly as it was. To play a given deal, apply its
    /// cards as [`Actor::Chance`].
    fn apply(
        &self,
        state: &mut Self::State,
        by: Actor,
        action: Action,
    ) -> Result<Self::Undo, Illegal>;

    /// Takes back the last action. `undo` came from applying it.
    fn undo(&self, state: &mut Self::State, undo: Self::Undo);

    /// Writes the result of each seat at a terminal node. Whole numbers, so
    /// that nothing is rounded. Every seat is overwritten, whatever `out` held
    /// before; the options of the game say how many make one
    /// chip or point.
    fn returns(&self, state: &Self::State, out: &mut [i64]);

    /// Writes down what this viewer knows. Called through [`SeatView::fill`].
    fn view(&self, state: &Self::State, viewer: Viewer, out: &mut ViewWriter<'_>);

    /// Adds the numbers named in [`Names::facts`] to an empty list. Called
    /// through [`SeatView::fill`], after [`view`](Game::view).
    ///
    /// They are there for convenience: start from the carried-in numbers and
    /// follow the events. [`mask`](Game::mask) may read the result instead of
    /// doing so again. Because they are computed from what the viewer knows and
    /// not from the state, they can tell no more than the rest of the view does.
    /// So remember nothing between two calls.
    ///
    /// Every viewer gets every number, and the list never changes its length. If
    /// a number does not exist for a viewer, as a spectator's own points, use a
    /// value that cannot occur otherwise and name it in [`Names::facts`]: "own
    /// points, -1 for a spectator".
    fn facts(&self, _known: &Knowledge, _out: &mut Vec<i64>) {}

    /// Adds the legal actions of the viewer to an empty mask. Called through
    /// [`legal_actions`], and only if the viewer is a seat that owes a decision.
    ///
    /// It sees the view alone, so a mask cannot betray a hidden card.
    /// [`apply`](Game::apply) decides from the state; [`check`] compares the two.
    fn mask(&self, view: &SeatView, out: &mut Mask);

    /// Writes an action in words. The same text in every situation.
    fn action_name(&self, by: Actor, action: Action, out: &mut String);
}

/// Something to do with a game that is known only while the program runs, such
/// as setting up tables for the id that a user typed. `visit` is compiled for
/// each game, so nothing is looked up during play.
pub trait GameVisitor {
    type Out;

    fn visit<G: Game, E: Encoder<G> + 'static>(self, game: G, encoder: E) -> Self::Out;
}
