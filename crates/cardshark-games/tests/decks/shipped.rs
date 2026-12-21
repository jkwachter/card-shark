use cardshark_core::cards::Deck;
use cardshark_games::decks::{french_52, kuhn_3, kuhn_4, leduc_6};

use super::checks::{check_deck, Expected};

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
    let expected = |cards, counts| Expected {
        types: cards,
        cards,
        attributes: counts,
    };
    check_deck(&kuhn_3(), &expected(3, &[("rank", &[1; 3], 0)]));
    check_deck(&kuhn_4(), &expected(4, &[("rank", &[1; 4], 0)]));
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
    assert_eq!(names(&kuhn_4()), ["jack", "queen", "king", "ace"]);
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

    // Written out once more, so that a slip in the definition is noticed.
    let ranks = "two three four five six seven eight nine ten jack queen king ace";
    let ranks = ranks
        .split(' ')
        .zip("2 3 4 5 6 7 8 9 10 J Q K A".split(' '));
    let suits = [
        ("clubs", "♣"),
        ("diamonds", "♦"),
        ("hearts", "♥"),
        ("spades", "♠"),
    ];
    let deck = french_52();
    let mut cards = deck.card_types();
    for (rank, rank_symbol) in ranks {
        for (suit, suit_symbol) in suits {
            let label = deck.label(cards.next().unwrap());
            assert_eq!(label.name(), format!("{rank} of {suit}"));
            assert_eq!(label.symbol(), format!("{rank_symbol}{suit_symbol}"));
        }
    }
    assert_eq!(cards.next(), None);
}

/// With the test above, this also fixes the names and symbols of the values.
#[test]
fn values_are_called_what_the_cards_say() {
    for deck in [french_52(), kuhn_3(), kuhn_4(), leduc_6()] {
        for card in deck.card_types() {
            let labels: Vec<_> = deck
                .attributes()
                .map(|a| deck.value_label(deck.value(card, a).unwrap()))
                .collect();
            let names: Vec<_> = labels.iter().map(|label| label.name()).collect();
            let symbols: String = labels.iter().map(|label| label.symbol()).collect();
            assert_eq!(deck.label(card).name(), names.join(" of "));
            assert_eq!(deck.label(card).symbol(), symbols);
        }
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
    assert_eq!(contract(&kuhn_4()), include_str!("kuhn-4.v1.txt"));
    assert_eq!(contract(&leduc_6()), include_str!("leduc-6.v1.txt"));
}
