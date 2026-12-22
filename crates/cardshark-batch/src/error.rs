use std::error::Error;
use std::fmt;

use cardshark_core::game::{CarriedInError, GameNumber, Seat};
use cardshark_core::rng::GameNumberTooLarge;

use crate::LegalAction;

/// Why a call to a [`Batch`](crate::Batch) did not do what was asked.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum BatchError {
    /// An action was not legal. No table moved and no buffer changed.
    Refused(Refusal),
    /// No deal starts from the numbers that were carried in.
    CarriedIn(CarriedInError),
    /// A deal was over before any seat had to decide. Its result would belong to
    /// no row, so the batch stops instead of dropping it.
    NoDecision { table: usize, number: GameNumber },
    /// An environment has played all games that its numbers can tell apart.
    OutOfGames(GameNumberTooLarge),
    /// The actions of a lobby game are not given out, because some are secret.
    Lobby,
    /// The actions of an unfinished game do not fit the game with this number.
    /// `turn` counts them from 0 and tells the first that does not fit.
    Replay {
        table: usize,
        number: GameNumber,
        turn: usize,
    },
    /// An earlier call stopped halfway, so some tables have moved and others
    /// have not. Make a new batch.
    Broken,
}

/// An action that the rules do not allow now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refusal {
    pub table: usize,
    pub seat: Seat,
    /// As it was given, also if the game has no action with this number.
    pub action: i64,
    /// The word for it, if the game has such an action.
    pub name: Option<String>,
    /// What was legal, by number.
    pub legal: Vec<LegalAction>,
}

impl fmt::Display for BatchError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Refused(refusal) => refusal.fmt(f),
            Self::CarriedIn(error) => error.fmt(f),
            Self::NoDecision { table, number } => write!(
                f,
                "table {table}: game {} of environment {} was over before any seat had to \
                 decide. A batch cannot report such a deal yet",
                number.game, number.env
            ),
            Self::OutOfGames(error) => error.fmt(f),
            Self::Lobby => f.write_str("the actions of a lobby game are not given out"),
            Self::Replay {
                table,
                number,
                turn,
            } => write!(
                f,
                "table {table}: action {turn} of game {} is not legal there, or ends the game",
                number.game
            ),
            Self::Broken => f.write_str(
                "an earlier call stopped halfway, so some tables have moved and others have \
                 not. Make a new batch",
            ),
        }
    }
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "table {}: seat {} may not choose ",
            self.table,
            self.seat.index()
        )?;
        match &self.name {
            Some(name) => write!(f, "{name:?}")?,
            None => write!(f, "number {}", self.action)?,
        }
        let legal: Vec<_> = self.legal.iter().map(|l| l.name.as_str()).collect();
        write!(f, " now; legal: {}", legal.join(", "))
    }
}

impl Error for BatchError {}

impl From<CarriedInError> for BatchError {
    fn from(error: CarriedInError) -> Self {
        Self::CarriedIn(error)
    }
}

impl From<GameNumberTooLarge> for BatchError {
    fn from(error: GameNumberTooLarge) -> Self {
        Self::OutOfGames(error)
    }
}
