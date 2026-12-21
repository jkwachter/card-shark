use cardshark_core::cards::{Deck, Label};

use super::checks::{check_deck, Expected};

/// A deck that nobody plays with, made to break habits: five suits, four
/// ranks, every card twice, and a fool that has no suit and no rank and comes
/// three times.
pub fn invented_deck() -> Deck {
    let suits = [
        ("moons", "☾", "m"),
        ("suns", "☉", "u"),
        ("stars", "★", "t"),
        ("clouds", "☁", "c"),
        ("flakes", "❄", "f"),
    ];
    let ranks = [
        ("one", "1", "1"),
        ("two", "2", "2"),
        ("three", "3", "3"),
        ("crown", "♔", "K"),
    ];
    let label = |(name, symbol, code)| Label::new(name, symbol, code);
    let mut deck = Deck::builder("invented-43", 1);
    deck.attribute("suit", suits.map(label))
        .attribute("rank", ranks.map(label));
    // The fool stands first, so a suit cannot be computed from a card's number.
    deck.card(Label::new("fool", "☺", "F"), 3, &[]);
    for (rank, rank_symbol, rank_code) in ranks {
        for (suit, suit_symbol, suit_code) in suits {
            let label = Label::new(
                format!("{rank} of {suit}"),
                format!("{rank_symbol}{suit_symbol}"),
                format!("{rank_code}{suit_code}"),
            );
            deck.card(label, 2, &[("suit", suit_code), ("rank", rank_code)]);
        }
    }
    deck.build().unwrap()
}

#[test]
fn invented_deck_passes_the_checks() {
    let expected = Expected {
        types: 21,
        cards: 43,
        attributes: &[("suit", &[8; 5], 3), ("rank", &[10; 4], 3)],
    };
    check_deck(&invented_deck(), &expected);
}

#[test]
fn the_fool_has_no_suit() {
    let deck = invented_deck();
    let suit = deck.attribute_named("suit").unwrap();
    let fool = deck.parse("fool").unwrap();
    assert_eq!(deck.value(fool, suit), None);
    assert_eq!(deck.copies(fool), 3);
    let without = deck.card_types().filter(|&c| deck.value(c, suit).is_none());
    assert_eq!(without.collect::<Vec<_>>(), [fool]);
}
