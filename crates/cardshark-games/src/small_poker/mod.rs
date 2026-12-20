//! Kuhn poker and Leduc hold'em, two small games for research. They are two
//! members of one family: each player gets one card, and before every betting
//! round but the first a card is laid open for all.

mod betting;
mod encoder;
mod rules;
mod schema;

use cardshark_core::cards::Deck;
use cardshark_core::variant::{Metadata, Payoff, Value, Variant};

use crate::decks;

pub use encoder::SmallPokerEncoder;
pub use rules::{SmallPoker, State};
pub use schema::{kuhn, leduc};
pub(crate) use schema::{KUHN, LEDUC};

/// Seats for which the rules have room.
const MOST_SEATS: usize = 3;

/// A variant in the form the rules need.
#[derive(Clone, Debug)]
struct Stakes {
    players: usize,
    /// In chips, as all amounts.
    ante: i64,
    rounds: Vec<Round>,
}

#[derive(Clone, Copy, Debug)]
struct Round {
    /// How much a bet or raise adds.
    raise: i64,
    /// How many bets and raises are allowed.
    cap: i64,
}

impl Round {
    /// Everybody acts once, and once more after each raise by somebody else.
    fn most_moves(&self, players: usize) -> usize {
        players + count(self.cap) * (players - 1)
    }
}

impl Stakes {
    /// The most that one seat can pay in a deal.
    fn most_paid(&self) -> i64 {
        let raises = self.rounds.iter().map(|round| round.raise * round.cap);
        self.ante + raises.sum::<i64>()
    }

    /// # Panics
    /// If the variant belongs to another game.
    fn of(variant: &Variant) -> Stakes {
        let numbers = |option| match variant.get(option) {
            Some(Value::Numbers(list)) => list.iter().copied(),
            _ => panic!("{:?} has no list {option:?}", variant.game()),
        };
        let rounds = numbers("raise_sizes").zip(numbers("raise_caps"));
        Stakes {
            players: count(number(variant, "players")),
            ante: number(variant, "ante"),
            rounds: rounds.map(|(raise, cap)| Round { raise, cap }).collect(),
        }
    }
}

fn count(n: i64) -> usize {
    usize::try_from(n).expect("the schema allows no negative number")
}

/// The number an option is set to.
///
/// # Panics
/// If the variant has no such option.
fn number(variant: &Variant, option: &str) -> i64 {
    match variant.get(option) {
        Some(Value::Number(n)) => *n,
        _ => panic!("{:?} has no number {option:?}", variant.game()),
    }
}

fn deck(variant: &Variant) -> Deck {
    match (variant.game(), number(variant, "ranks")) {
        (KUHN, 3) => decks::kuhn_3(),
        (KUHN, 4) => decks::kuhn_4(),
        (LEDUC, 3) => decks::leduc_6(),
        _ => panic!("there is no deck for {variant:?}"),
    }
}

/// What follows from a variant of [`kuhn`] or [`leduc`].
///
/// # Panics
/// If the variant belongs to another game.
pub fn metadata(variant: &Variant) -> Metadata {
    let deck = deck(variant);
    let stakes = Stakes::of(variant);
    let most_paid = stakes.most_paid();
    let Stakes {
        players, rounds, ..
    } = stakes;
    let opponents = i64::try_from(players - 1).expect("few players");
    let decisions = rounds.iter().map(|round| round.most_moves(players));
    Metadata {
        deck: (deck.id().to_owned(), deck.version()),
        seats: players,
        action_version: betting::ACTION_VERSION,
        payoff: Payoff::ZeroSum,
        return_scale: 1,
        return_bounds: vec![-most_paid..=most_paid * opponents; players],
        // Fold, call and raise. Without room for a raise after a bet, two.
        most_legal_actions: if rounds.iter().any(|round| round.cap > 1) {
            3
        } else {
            2
        },
        most_decisions: decisions.sum(),
        most_chance_actions: players + rounds.len() - 1,
    }
}
