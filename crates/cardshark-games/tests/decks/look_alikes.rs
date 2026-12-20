//! Decks in which different cards have the same print.

use cardshark_core::cards::{Deck, Label};
use cardshark_games::decks::french_52;

use super::checks::{check_deck, Expected};

/// The French deck, taken over card by card, and two jokers with one picture.
#[test]
fn french_deck_with_two_jokers() {
    let french = french_52();
    let mut builder = Deck::builder("french-54", 1);
    for attribute in french.attributes() {
        let labels = french
            .values(attribute)
            .map(|value| french.value_label(value).clone());
        builder.attribute(french.attribute_name(attribute), labels);
    }
    for card in french.card_types() {
        let mut values = Vec::new();
        for attribute in french.attributes() {
            if let Some(value) = french.value(card, attribute) {
                let code = french.value_label(value).code();
                values.push((french.attribute_name(attribute), code));
            }
        }
        builder.card(french.label(card).clone(), french.copies(card), &values);
    }
    builder
        .card(Label::new("red joker", "🃏", "Jkr"), 1, &[])
        .card(Label::new("black joker", "🃏", "Jkb"), 1, &[]);
    let deck = builder.build().unwrap();

    let expected = Expected {
        types: 54,
        cards: 54,
        attributes: &[("rank", &[4; 13], 2), ("suit", &[13; 4], 2)],
    };
    check_deck(&deck, &expected);
    assert_ne!(deck.parse("Jkr"), deck.parse("Jkb"));
    assert!(deck.parse("🃏").is_err());
    for card in french.card_types() {
        assert_eq!(deck.label(card), french.label(card));
    }
}

/// Numbers in four colours, where only the colour tells one 7 from another:
/// 0 once and 1 to 9 twice in each colour, and four wild cards.
#[test]
fn colour_deck() {
    let colours = [
        ("red", "▲", "r"),
        ("yellow", "■", "y"),
        ("green", "●", "g"),
        ("blue", "◆", "b"),
    ];
    let numbers = (0..=9).map(|i| Label::new(i.to_string(), i.to_string(), i.to_string()));
    let mut builder = Deck::builder("colours-80", 1);
    builder
        .attribute(
            "colour",
            colours.map(|(name, symbol, code)| Label::new(name, symbol, code)),
        )
        .attribute("number", numbers);
    for (colour, _, code) in colours {
        for i in 0..=9 {
            let number = i.to_string();
            let label = Label::new(format!("{colour} {i}"), &number, format!("{code}{i}"));
            let copies = if i == 0 { 1 } else { 2 };
            builder.card(label, copies, &[("colour", colour), ("number", &number)]);
        }
    }
    builder.card(Label::new("wild card", "W", "wild"), 4, &[]);
    let deck = builder.build().unwrap();

    let expected = Expected {
        types: 41,
        cards: 80,
        attributes: &[
            ("colour", &[19; 4], 4),
            ("number", &[4, 8, 8, 8, 8, 8, 8, 8, 8, 8], 4),
        ],
    };
    check_deck(&deck, &expected);
    assert!(deck.parse("7").is_err());
}
