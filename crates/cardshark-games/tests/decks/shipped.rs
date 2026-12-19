use cardshark_core::cards::Deck;
use cardshark_games::decks::{french_52, kuhn_3, leduc_6};

use crate::checks::{check_deck, Expected};

#[test]
fn french_deck() {
    let expected = Expected {
        types: 52,
        cards: 52,
        attributes: &[("rank", &[4; 13], 0), ("suit", &[13; 4], 0)],
    };
    check_deck(&french_52(), &expected);
}

#[test]
fn kuhn_deck() {
    let expected = Expected {
        types: 3,
        cards: 3,
        attributes: &[("rank", &[1; 3], 0)],
    };
    check_deck(&kuhn_3(), &expected);
}

#[test]
fn leduc_deck() {
    let expected = Expected {
        types: 6,
        cards: 6,
        attributes: &[("rank", &[2; 3], 0), ("suit", &[3; 2], 0)],
    };
    check_deck(&leduc_6(), &expected);
}

fn names(deck: &Deck) -> Vec<&str> {
    deck.card_types().map(|c| deck.label(c).name()).collect()
}

#[test]
fn cards_are_called_by_their_usual_names() {
    assert_eq!(names(&kuhn_3()), ["jack", "queen", "king"]);
    assert_eq!(
        names(&leduc_6()),
        [
            "jack of hearts",
            "jack of spades",
            "queen of hearts",
            "queen of spades",
            "king of hearts",
            "king of spades"
        ]
    );
    let deck = french_52();
    for (code, symbol, name) in [
        ("2c", "2♣", "two of clubs"),
        ("Td", "10♦", "ten of diamonds"),
        ("Qs", "Q♠", "queen of spades"),
        ("Ah", "A♥", "ace of hearts"),
    ] {
        let label = deck.label(deck.parse(code).unwrap());
        assert_eq!((label.symbol(), label.name()), (symbol, name));
    }
}

/// Everything about a deck that stored numbers and codes depend on.
fn contract(deck: &Deck) -> String {
    let mut text = format!("{} {}\n", deck.id(), deck.version());
    for attribute in deck.attributes() {
        text += deck.attribute_name(attribute);
        text.push(':');
        for value in deck.values(attribute) {
            text += &format!(" {}", deck.value_label(value).code());
        }
        text.push('\n');
    }
    for card in deck.card_types() {
        let code = deck.label(card).code();
        text += &format!("{} {code} x{}", card.index(), deck.copies(card));
        for attribute in deck.attributes() {
            if let Some(value) = deck.value(card, attribute) {
                let name = deck.attribute_name(attribute);
                text += &format!(" {name}={}", deck.value_label(value).code());
            }
        }
        text.push('\n');
    }
    text
}

/// Logs and models rely on these files. If this test fails, do not change the
/// file: give the deck a new version with a file of its own, and keep the old
/// definition for reading old data.
#[test]
fn published_decks_never_change() {
    assert_eq!(contract(&french_52()), include_str!("french-52.v1.txt"));
    assert_eq!(contract(&kuhn_3()), include_str!("kuhn-3.v1.txt"));
    assert_eq!(contract(&leduc_6()), include_str!("leduc-6.v1.txt"));
}
