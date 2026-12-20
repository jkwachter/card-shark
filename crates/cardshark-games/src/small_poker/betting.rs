use cardshark_core::game::Action;

use super::{Round, Stakes};

/// Rises if a number in [`Move::ALL`] gets another meaning.
pub(super) const ACTION_VERSION: u32 = 1;

/// What a player can do, in every game of this family.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Move {
    Fold,
    Check,
    Call,
    Bet,
    Raise,
}

impl Move {
    /// In the order of their numbers as actions. The order never changes.
    pub const ALL: [Move; 5] = [Move::Fold, Move::Check, Move::Call, Move::Bet, Move::Raise];

    pub fn from_action(action: Action) -> Option<Move> {
        Move::ALL.get(action.index()).copied()
    }

    pub fn action(self) -> Action {
        Action::new(self as usize)
    }

    pub fn name(self) -> &'static str {
        match self {
            Move::Fold => "fold",
            Move::Check => "check",
            Move::Call => "call",
            Move::Bet => "bet",
            Move::Raise => "raise",
        }
    }

    /// Whether the rules allow it: is there something to call, and may the bet
    /// still rise in this round?
    pub fn allowed(self, to_call: bool, may_raise: bool) -> bool {
        match self {
            Move::Fold | Move::Call => to_call,
            Move::Check => !to_call,
            Move::Bet => !to_call && may_raise,
            Move::Raise => to_call && may_raise,
        }
    }
}

/// What the moves so far add up to. Everybody at the table knows it, so the
/// rules follow it in the state, and a seat follows it in its view.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Betting {
    /// The round that is being played, from 0.
    pub round: usize,
    /// The seat to act, unless the betting is over.
    pub turn: usize,
    /// What each seat has paid, the ante included.
    pub paid: [i64; 2],
    /// Bets and raises in this round.
    raises: i64,
    /// Whether the first player of this round has acted.
    begun: bool,
    pub folded: Option<usize>,
    /// Nobody will act any more.
    pub over: bool,
}

impl Betting {
    pub fn new(stakes: &Stakes) -> Betting {
        Betting {
            round: 0,
            turn: 0,
            paid: [stakes.ante; 2],
            raises: 0,
            begun: false,
            folded: None,
            over: false,
        }
    }

    /// How many bets and raises are still allowed in this round. 0 once the
    /// betting is over.
    pub fn raises_left(&self, stakes: &Stakes) -> i64 {
        if self.over {
            return 0;
        }
        stakes.rounds[self.round].cap - self.raises
    }

    /// Whether this move is legal for the seat to act.
    pub fn allows(&self, made: Move, stakes: &Stakes) -> bool {
        let to_call = self.paid[0] != self.paid[1];
        !self.over && made.allowed(to_call, self.raises_left(stakes) > 0)
    }

    /// Carries out a legal move.
    pub fn make(&mut self, made: Move, stakes: &Stakes) {
        let (seat, other) = (self.turn, 1 - self.turn);
        let Round { raise, .. } = stakes.rounds[self.round];
        // Two players: a call always ends the round, a check only as an answer
        // to a check.
        let round_ends = match made {
            Move::Fold => {
                self.folded = Some(seat);
                self.over = true;
                return;
            }
            Move::Check => self.begun,
            Move::Call => {
                self.paid[seat] = self.paid[other];
                true
            }
            Move::Bet | Move::Raise => {
                self.paid[seat] = self.paid[other] + raise;
                self.raises += 1;
                false
            }
        };
        self.turn = other;
        self.begun = true;
        if round_ends {
            self.turn = 0;
            self.raises = 0;
            self.begun = false;
            self.over = self.round + 1 == stakes.rounds.len();
            self.round += usize::from(!self.over);
        }
    }
}
