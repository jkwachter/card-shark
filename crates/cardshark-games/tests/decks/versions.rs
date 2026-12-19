//! A later version of a deck must not make older data unreadable.

use cardshark_core::cards::{CardType, Deck, Label};

/// What a log keeps: which deck, which version of it, and card numbers.
struct Stored {
    deck: String,
    version: u32,
    cards: Vec<usize>,
}

fn store(deck: &Deck, codes: &str) -> Stored {
    Stored {
        deck: deck.id().to_owned(),
        version: deck.version(),
        cards: codes
            .split(' ')
            .map(|code| deck.parse(code).unwrap().index())
            .collect(),
    }
}

/// Finds the definition the data was written with, and the cards in it.
fn read<'a>(stored: &Stored, known: &'a [Deck]) -> Option<(&'a Deck, Vec<CardType>)> {
    let deck = known
        .iter()
        .find(|deck| deck.id() == stored.deck && deck.version() == stored.version)?;
    let cards: Option<Vec<_>> = stored.cards.iter().map(|&i| deck.card_type(i)).collect();
    Some((deck, cards?))
}

fn codes(deck: &Deck, cards: &[CardType]) -> String {
    let codes: Vec<_> = cards.iter().map(|&c| deck.label(c).code()).collect();
    codes.join(" ")
}

fn build(version: u32, codes: &[&str]) -> Deck {
    let mut deck = Deck::builder("growing", version);
    for &code in codes {
        deck.card(Label::new(code, code, code), 1, &[]);
    }
    deck.build().unwrap()
}

#[test]
fn old_data_stays_readable_after_a_renumbering() {
    let old = build(1, &["A", "B", "C"]);
    let stored = store(&old, "C A");

    // Version 2 adds a card in front and changes the order.
    let known = [old, build(2, &["new", "C", "B", "A"])];
    let (deck, cards) = read(&stored, &known).unwrap();
    assert_eq!(deck.version(), 1);
    assert_eq!(codes(deck, &cards), "C A");

    // The numbers alone would name other cards in version 2. The codes carry
    // the cards over.
    let new = &known[1];
    let same_numbers: Vec<_> = stored
        .cards
        .iter()
        .map(|&i| new.card_type(i).unwrap())
        .collect();
    assert_eq!(codes(new, &same_numbers), "B new");
    let moved: Vec<_> = cards
        .iter()
        .map(|&card| new.parse(deck.label(card).code()).unwrap())
        .collect();
    assert_eq!(codes(new, &moved), "C A");
}

#[test]
fn data_of_an_unknown_version_is_not_guessed() {
    let stored = store(&build(3, &["A"]), "A");
    assert!(read(&stored, &[build(1, &["A"])]).is_none());
}
