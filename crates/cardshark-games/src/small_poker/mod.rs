//! Kuhn poker and Leduc hold'em, two small games for research. They are two
//! members of one family: each player gets one card, and before every betting
//! round but the first a card is laid open for all.

mod betting;
mod rules;
mod schema;

use cardshark_core::cards::Deck;
use cardshark_core::variant::{Metadata, Payoff, Value, Variant};

use crate::decks;

pub use rules::{SmallPoker, State};
pub use schema::{kuhn, leduc};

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

impl Stakes {
    /// # Panics
    /// If the variant belongs to another game.
    fn of(variant: &Variant) -> Stakes {
        let number = |option| match variant.get(option) {
            Some(Value::Number(n)) => *n,
            _ => panic!("{:?} has no number {option:?}", variant.game()),
        };
        let numbers = |option| match variant.get(option) {
            Some(Value::Numbers(list)) => list.iter().copied(),
            _ => panic!("{:?} has no list {option:?}", variant.game()),
        };
        let rounds = numbers("raise_sizes").zip(numbers("raise_caps"));
        Stakes {
            players: count(number("players")),
            ante: number("ante"),
            rounds: rounds.map(|(raise, cap)| Round { raise, cap }).collect(),
        }
    }
}

fn count(n: i64) -> usize {
    usize::try_from(n).expect("the schema allows no negative number")
}

fn deck(variant: &Variant) -> Deck {
    match variant.game() {
        schema::KUHN => decks::kuhn_3(),
        schema::LEDUC => decks::leduc_6(),
        game => panic!("{game:?} is another game"),
    }
}

/// What follows from a variant of [`kuhn`] or [`leduc`].
///
/// # Panics
/// If the variant belongs to another game.
pub fn metadata(variant: &Variant) -> Metadata {
    let deck = deck(variant);
    let Stakes {
        players,
        ante,
        rounds,
    } = Stakes::of(variant);
    let raises = rounds.iter().map(|round| round.raise * round.cap);
    let most_paid = ante + raises.sum::<i64>();
    let opponents = i64::try_from(players - 1).expect("few players");
    // In each round everybody acts once, and once more after each raise by
    // somebody else.
    let decisions = rounds
        .iter()
        .map(|round| players + count(round.cap) * (players - 1));
    Metadata {
        deck: (deck.id().to_owned(), deck.version()),
        seats: players,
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
