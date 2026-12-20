use cardshark_core::game::Action;

use super::{Round, Stakes, MOST_SEATS};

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
    pub paid: [i64; MOST_SEATS],
    /// The seats that have not folded. A seat that nobody sits on is not one.
    pub playing: [bool; MOST_SEATS],
    /// Bets and raises in this round.
    raises: i64,
    /// How many seats must still act before the round ends, unless somebody
    /// raises.
    to_act: usize,
    /// Nobody will act any more.
    pub over: bool,
}

impl Betting {
    pub fn new(stakes: &Stakes) -> Betting {
        Betting {
            round: 0,
            turn: 0,
            paid: std::array::from_fn(|seat| {
                if seat < stakes.players {
                    stakes.ante
                } else {
                    0
                }
            }),
            playing: std::array::from_fn(|seat| seat < stakes.players),
            raises: 0,
            to_act: stakes.players,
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
        let to_call = self.paid[self.turn] < self.highest();
        !self.over && made.allowed(to_call, self.raises_left(stakes) > 0)
    }

    /// The most that a seat has paid.
    fn highest(&self) -> i64 {
        self.paid.into_iter().fold(0, i64::max)
    }

    /// How many seats have not folded.
    pub fn players_left(&self) -> usize {
        self.playing.iter().filter(|&&playing| playing).count()
    }

    /// The first seat from here on that has not folded, round the table.
    fn next_from(&self, seat: usize) -> usize {
        let seats = (seat..seat + MOST_SEATS).map(|seat| seat % MOST_SEATS);
        seats
            .into_iter()
            .find(|&seat| self.playing[seat])
            .expect("somebody is left")
    }

    /// Carries out a legal move.
    pub fn make(&mut self, made: Move, stakes: &Stakes) {
        let seat = self.turn;
        let Round { raise, .. } = stakes.rounds[self.round];
        self.to_act -= 1;
        match made {
            Move::Fold => {
                self.playing[seat] = false;
                if self.players_left() == 1 {
                    self.over = true;
                    return;
                }
            }
            Move::Check => {}
            Move::Call => self.paid[seat] = self.highest(),
            Move::Bet | Move::Raise => {
                self.paid[seat] = self.highest() + raise;
                self.raises += 1;
                // Everybody else has to answer.
                self.to_act = self.players_left() - 1;
            }
        }
        self.turn = self.next_from(seat + 1);
        if self.to_act == 0 {
            self.turn = self.next_from(0);
            self.raises = 0;
            self.to_act = self.players_left();
            self.over = self.round + 1 == stakes.rounds.len();
            self.round += usize::from(!self.over);
        }
    }
}
