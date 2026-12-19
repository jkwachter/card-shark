use std::error::Error;
use std::fmt;

use super::{Action, Actor, Game, Illegal, Mask, Node, Seat};
use crate::view::{SeatView, Viewer};

/// Puts the legal actions of the viewer into `mask`. It is empty if the viewer
/// owes no decision.
pub fn legal_actions<G: Game>(game: &G, view: &SeatView, mask: &mut Mask) {
    mask.reset(game.action_count());
    if let Viewer::Seat(seat) = view.knowledge().viewer() {
        if view.status().owing().contains(seat) {
            game.mask(view, mask);
        }
    }
}

/// Chooses an outcome of a chance node. `draw` is given the sum n of all
/// weights and returns a number from 0 to n - 1; the outcome is the first one
/// whose running sum exceeds it.
///
/// # Panics
/// If this is no chance node, or `draw` returns n or more.
pub fn draw_outcome<G: Game>(game: &G, state: &G::State, draw: impl FnOnce(u32) -> u32) -> Action {
    let mut sum = 0;
    game.outcomes(state, |_, weight| sum += weight);
    assert!(sum > 0, "nothing can happen here");
    let drawn = draw(sum);
    assert!(drawn < sum, "{drawn} was drawn from {sum}");
    let (mut sum, mut chosen) = (0, None);
    game.outcomes(state, |action, weight| {
        sum += weight;
        if chosen.is_none() && drawn < sum {
            chosen = Some(action);
        }
    });
    chosen.expect("the weights are the same as before")
}

/// Like [`Game::apply`], but the error says what would have been legal.
pub fn apply_checked<G: Game>(
    game: &G,
    state: &mut G::State,
    by: Actor,
    action: Action,
) -> Result<G::Undo, IllegalAction> {
    game.apply(state, by, action)
        .map_err(|Illegal { by, action }| {
            let name = |action: Action| {
                if by != Actor::Chance && action.index() >= game.action_count() {
                    return format!("number {}", action.index());
                }
                let mut text = String::new();
                game.action_name(by, action, &mut text);
                text
            };
            let mut legal = Vec::new();
            match by {
                Actor::Chance if game.node(state) == Node::Chance => {
                    game.outcomes(state, |action, _| legal.push(name(action)));
                }
                Actor::Seat(seat) if seat.index() < game.seats() => {
                    let (mut view, mut mask) = (SeatView::new(), Mask::new());
                    view.fill(game, state, Viewer::Seat(seat));
                    legal_actions(game, &view, &mut mask);
                    legal.extend(mask.iter().map(name));
                }
                _ => {}
            }
            IllegalAction {
                by,
                action,
                legal,
                name: name(action),
            }
        })
}

/// The rules refused an action.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IllegalAction {
    pub by: Actor,
    pub action: Action,
    /// The refused action in words.
    pub name: String,
    /// What was legal, in words. Empty if it was not this actor's turn.
    pub legal: Vec<String>,
}

impl fmt::Display for IllegalAction {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.by {
            Actor::Chance => write!(f, "{:?} cannot happen now; ", self.name)?,
            Actor::Seat(seat) => {
                write!(
                    f,
                    "seat {} may not choose {:?} now; ",
                    seat.index(),
                    self.name
                )?;
            }
        }
        if self.legal.is_empty() {
            f.write_str("it has nothing to decide")
        } else {
            write!(f, "legal: {}", self.legal.join(", "))
        }
    }
}

impl Error for IllegalAction {}

/// Which game this was, so that it can be dealt again.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct GameNumber {
    pub env: u32,
    pub game: u64,
    /// The deal within a match.
    pub shuffle: u32,
}

/// One action of a finished game.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Move {
    pub by: Actor,
    pub action: Action,
    /// How many actions were legal, this one included.
    pub legal: usize,
}

/// Everything that happened in a game, hidden cards included. It is meant for
/// tests and statistics and cannot be reached from a [`SeatView`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FinishedGame {
    pub number: GameNumber,
    pub moves: Vec<Move>,
    /// The result of each seat.
    pub returns: Vec<i64>,
}

/// Plays one game to its end: `draw` decides chance as in [`draw_outcome`], and
/// `choose` the actions of all seats. If several seats owe a decision, the
/// lowest is asked first; no other seat can see that.
///
/// This is the plain way to play, written to be read and compared with. It is
/// not built for speed.
pub fn play<G: Game>(
    game: &G,
    carried: &[i64],
    number: GameNumber,
    mut draw: impl FnMut(u32) -> u32,
    mut choose: impl FnMut(&SeatView, &Mask) -> Action,
) -> Result<FinishedGame, Box<dyn Error + Send + Sync>> {
    let mut state = game.start(carried)?;
    let (mut view, mut mask, mut moves) = (SeatView::new(), Mask::new(), Vec::new());
    loop {
        let (by, action, legal) = match game.node(&state) {
            Node::Terminal => break,
            Node::Chance => {
                let mut outcomes = 0;
                game.outcomes(&state, |_, _| outcomes += 1);
                (
                    Actor::Chance,
                    draw_outcome(game, &state, &mut draw),
                    outcomes,
                )
            }
            Node::Decision(seats) => {
                let seat: Seat = seats.iter().next().expect("somebody decides");
                view.fill(game, &state, Viewer::Seat(seat));
                legal_actions(game, &view, &mut mask);
                (Actor::Seat(seat), choose(&view, &mask), mask.count())
            }
        };
        apply_checked(game, &mut state, by, action)?;
        moves.push(Move { by, action, legal });
    }
    let mut returns = vec![0; game.seats()];
    game.returns(&state, &mut returns);
    Ok(FinishedGame {
        number,
        moves,
        returns,
    })
}
