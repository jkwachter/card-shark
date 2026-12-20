use std::collections::{HashMap, HashSet};

use cardshark_core::cards::Deck;

/// What is known about a deck from its description, to compare with its data.
pub struct Expected<'a> {
    pub types: usize,
    pub cards: usize,
    /// Each attribute in order, with the number of cards for each value in
    /// order, and the number of cards that do not have the attribute.
    pub attributes: &'a [(&'a str, &'a [usize], usize)],
}

pub fn check_deck(deck: &Deck, expected: &Expected) {
    print_faces(deck);
    check_numbering(deck, expected);
    check_texts(deck);
    check_attributes(deck, expected);
}

fn check_numbering(deck: &Deck, expected: &Expected) {
    assert_eq!(deck.type_count(), expected.types);
    assert_eq!(deck.card_count(), expected.cards);
    assert_eq!(deck.card_types().count(), expected.types);
    for (i, card) in deck.card_types().enumerate() {
        assert_eq!(card.index(), i);
        assert_eq!(deck.card_type(i), Some(card));
    }
    assert_eq!(deck.card_type(expected.types), None);

    // The single cards are the types in order, each as often as it has copies.
    let cards: Vec<_> = deck.cards().collect();
    assert_eq!(cards.len(), expected.cards);
    assert!(cards.is_sorted());
    for card in deck.card_types() {
        let count = cards.iter().filter(|&&c| c == card).count();
        assert!(count > 0);
        assert_eq!(count, deck.copies(card));
    }
}

fn check_texts(deck: &Deck) {
    let mut names = HashSet::new();
    for card in deck.card_types() {
        let label = deck.label(card);
        assert!(!label.name().is_empty());
        assert!(names.insert(label.name()), "{} twice", label.name());
        assert_eq!(deck.parse(label.name()), Ok(card));
        assert_eq!(deck.parse(label.code()), Ok(card));
        // A symbol is read back unless another card looks the same.
        let alike = deck
            .card_types()
            .filter(|&c| deck.label(c).symbol() == label.symbol())
            .count();
        let expected = (alike == 1).then_some(card);
        assert_eq!(deck.parse(label.symbol()).ok(), expected);
    }
    // A hand written as codes can be read back, copies included.
    let written: Vec<_> = deck.cards().map(|card| deck.label(card).code()).collect();
    let read: Result<Vec<_>, _> = written
        .join(" ")
        .split(' ')
        .map(|code| deck.parse(code))
        .collect();
    assert_eq!(read.unwrap(), deck.cards().collect::<Vec<_>>());
    assert!(deck.parse("no such card").is_err());
}

fn check_attributes(deck: &Deck, expected: &Expected) {
    assert_eq!(deck.attributes().count(), expected.attributes.len());
    for (attribute, &(name, counts, without)) in deck.attributes().zip(expected.attributes) {
        assert_eq!(deck.attribute_name(attribute), name);
        assert_eq!(deck.attribute_named(name), Some(attribute));
        assert_eq!(deck.value_count(attribute), counts.len());

        let mut cards = HashMap::new();
        for card in deck.cards() {
            *cards.entry(deck.value(card, attribute)).or_insert(0) += 1;
        }
        assert_eq!(cards.get(&None).copied().unwrap_or(0), without, "no {name}");
        for (i, value) in deck.values(attribute).enumerate() {
            assert_eq!((value.attribute(), value.index()), (attribute, i));
            let label = deck.value_label(value);
            for text in [label.name(), label.symbol(), label.code()] {
                assert_eq!(deck.value_named(attribute, text), Some(value));
            }
            let count = cards.get(&Some(value)).copied().unwrap_or(0);
            assert_eq!(count, counts[i], "{name} {}", label.name());
        }
    }
    assert_eq!(deck.attribute_named("no such attribute"), None);
}

/// Shown by `cargo test -p cardshark-games --test all decks:: -- --nocapture`.
fn print_faces(deck: &Deck) {
    let mut lines = format!("{}, version {}\n", deck.id(), deck.version());
    for card in deck.card_types() {
        let label = deck.label(card);
        lines += &format!(
            "  {:3} x{} {} {} ({})",
            card.index(),
            deck.copies(card),
            label.symbol(),
            label.code(),
            label.name()
        );
        for attribute in deck.attributes() {
            let name = deck.attribute_name(attribute);
            lines += &match deck.value(card, attribute) {
                Some(value) => {
                    let label = deck.value_label(value);
                    format!(
                        "; {name}: {}, {}, {}",
                        label.name(),
                        label.symbol(),
                        label.code()
                    )
                }
                None => format!("; no {name}"),
            };
        }
        lines.push('\n');
    }
    println!("{lines}");
}
