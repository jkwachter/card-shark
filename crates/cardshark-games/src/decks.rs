//! The decks that cardshark ships: the French 52-card deck and three small
//! decks taken from it.
//!
//! They are defined here and not in `cardshark-core`, so that the core and the
//! batch engine cannot assume them even by mistake. Both must build without
//! this crate.
//!
//! **The numbering is final.** Ranks ascend from 2 to ace, and within a rank the
//! suits are clubs, diamonds, hearts, spades: 2♣ is 0, 2♦ is 1, A♠ is 51. The
//! suits stand in the order of Bridge (Laws of Duplicate Bridge 2017, Law 1A),
//! and the whole order is that of OpenSpiel's Hearts (`hearts.h`, version
//! 2.0.2). It is only a numbering. In some games the ace is low and suits have
//! no order at all.
//!
//! A change to a deck that is in use needs a new version of its definition. See
//! [`cardshark_core::cards`] for what counts as a change.

use cardshark_core::cards::{Deck, Label};

/// Name, symbol and code of each rank, in ascending order.
const RANKS: [(&str, &str, &str); 13] = [
    ("two", "2", "2"),
    ("three", "3", "3"),
    ("four", "4", "4"),
    ("five", "5", "5"),
    ("six", "6", "6"),
    ("seven", "7", "7"),
    ("eight", "8", "8"),
    ("nine", "9", "9"),
    ("ten", "10", "T"),
    ("jack", "J", "J"),
    ("queen", "Q", "Q"),
    ("king", "K", "K"),
    ("ace", "A", "A"),
];

/// Name, symbol and code of each suit, in ascending order.
const SUITS: [(&str, &str, &str); 4] = [
    ("clubs", "♣", "c"),
    ("diamonds", "♦", "d"),
    ("hearts", "♥", "h"),
    ("spades", "♠", "s"),
];

/// The French deck of 52 cards, without jokers. Always version 1; a later
/// version gets a function of its own.
///
/// Attributes: `rank`, from 2 to ace, and `suit`.
pub fn french_52() -> Deck {
    ranks_and_suits("french-52", &RANKS, &SUITS)
}

/// The deck of Kuhn poker: jack, queen and king. Always version 1.
///
/// Attribute: `rank`. These cards have no suit, because the game has
/// just three cards that differ in strength (Kuhn 1950).
pub fn kuhn_3() -> Deck {
    ranks_only("kuhn-3", &RANKS[9..12])
}

/// The deck of Kuhn poker for three players: jack, queen, king and ace (four
/// cards that differ in strength, Szafron et al. 2013). Always version 1.
///
/// Attribute: `rank`.
pub fn kuhn_4() -> Deck {
    ranks_only("kuhn-4", &RANKS[9..])
}

/// One card for each rank, without a suit.
fn ranks_only(id: &str, ranks: &[(&str, &str, &str)]) -> Deck {
    let mut deck = Deck::builder(id, 1);
    deck.attribute("rank", labels(ranks));
    for &(name, symbol, code) in ranks {
        deck.card(Label::new(name, symbol, code), 1, &[("rank", code)]);
    }
    deck.build().expect("the definition is constant and tested")
}

/// The deck of Leduc hold'em: jack, queen and king in two suits (Southey et
/// al. 2005). Always version 1.
///
/// Attributes: `rank` and `suit`. The paper speaks of two suits with three cards
/// each and names none of them; hearts and spades are our choice.
pub fn leduc_6() -> Deck {
    ranks_and_suits("leduc-6", &RANKS[9..12], &SUITS[2..])
}

/// One card for each pair of rank and suit, ranks first.
fn ranks_and_suits(id: &str, ranks: &[(&str, &str, &str)], suits: &[(&str, &str, &str)]) -> Deck {
    let mut deck = Deck::builder(id, 1);
    deck.attribute("rank", labels(ranks))
        .attribute("suit", labels(suits));
    for (rank, rank_symbol, rank_code) in ranks {
        for (suit, suit_symbol, suit_code) in suits {
            let label = Label::new(
                format!("{rank} of {suit}"),
                format!("{rank_symbol}{suit_symbol}"),
                format!("{rank_code}{suit_code}"),
            );
            deck.card(label, 1, &[("rank", rank_code), ("suit", suit_code)]);
        }
    }
    deck.build().expect("the definition is constant and tested")
}

fn labels<'a>(texts: &'a [(&str, &str, &str)]) -> impl Iterator<Item = Label> + 'a {
    texts
        .iter()
        .map(|&(name, symbol, code)| Label::new(name, symbol, code))
}
