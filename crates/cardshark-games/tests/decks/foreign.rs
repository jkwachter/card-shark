//! Real card and tile sets that cardshark does not ship. They show that a later
//! version can add one without touching `cardshark-core`.
//!
//! Counts come from the composition of each set as it is sold. The codes and
//! some symbols are made up for these tests.

use cardshark_core::cards::{Deck, Label, Value};

use super::checks::{check_deck, Expected};

type Texts<'a> = [(&'a str, &'a str, &'a str)];

fn labels(texts: &Texts) -> Vec<Label> {
    texts
        .iter()
        .map(|&(name, symbol, code)| Label::new(name, symbol, code))
        .collect()
}

/// Labels "1" to "n", where name, symbol and code are the same.
fn numbers(n: u32) -> Vec<Label> {
    (1..=n)
        .map(|i| Label::new(i.to_string(), i.to_string(), i.to_string()))
        .collect()
}

/// One copy of each pair, written as rank and suit.
fn pairs(id: &str, suits: &Texts, ranks: &Texts) -> Deck {
    let mut deck = Deck::builder(id, 1);
    deck.attribute("suit", labels(suits))
        .attribute("rank", labels(ranks));
    for (suit, suit_symbol, suit_code) in suits {
        for (rank, rank_symbol, rank_code) in ranks {
            let label = Label::new(
                format!("{rank} of {suit}"),
                format!("{rank_symbol}{suit_symbol}"),
                format!("{rank_code}{suit_code}"),
            );
            deck.card(label, 1, &[("suit", suit), ("rank", rank)]);
        }
    }
    deck.build().unwrap()
}

/// The value of `attribute` on the card written as `card`.
fn value(deck: &Deck, card: &str, attribute: &str) -> Option<Value> {
    let attribute = deck.attribute_named(attribute).unwrap();
    deck.value(deck.parse(card).unwrap(), attribute)
}

#[test]
fn german_deck() {
    let deck = pairs(
        "german-32",
        &[
            ("bells", "🔔", "b"),
            ("hearts", "♥", "h"),
            ("leaves", "🍃", "l"),
            ("acorns", "🌰", "a"),
        ],
        &[
            ("seven", "7", "7"),
            ("eight", "8", "8"),
            ("nine", "9", "9"),
            ("ten", "10", "X"),
            ("unter", "U", "U"),
            ("ober", "O", "O"),
            ("king", "K", "K"),
            ("ace", "A", "A"),
        ],
    );
    let expected = Expected {
        types: 32,
        cards: 32,
        attributes: &[("suit", &[8; 4], 0), ("rank", &[4; 8], 0)],
    };
    check_deck(&deck, &expected);
    assert_eq!(deck.parse("O🍃"), deck.parse("ober of leaves"));
}

#[test]
fn italian_deck() {
    let deck = pairs(
        "italian-40",
        &[
            ("coins", "🪙", "d"),
            ("cups", "🏆", "c"),
            ("swords", "🗡", "s"),
            ("batons", "🥢", "b"),
        ],
        &[
            ("ace", "A", "A"),
            ("two", "2", "2"),
            ("three", "3", "3"),
            ("four", "4", "4"),
            ("five", "5", "5"),
            ("six", "6", "6"),
            ("seven", "7", "7"),
            ("knave", "F", "F"),
            ("knight", "C", "C"),
            ("king", "R", "R"),
        ],
    );
    let expected = Expected {
        types: 40,
        cards: 40,
        attributes: &[("suit", &[10; 4], 0), ("rank", &[4; 10], 0)],
    };
    check_deck(&deck, &expected);
}

/// The French tarot pack: 56 cards in suits, 21 trumps that have a number but
/// neither suit nor rank, and the excuse, which has none of the three.
#[test]
fn tarot_deck() {
    let suits = [
        ("clubs", "♣", "c"),
        ("diamonds", "♦", "d"),
        ("hearts", "♥", "h"),
        ("spades", "♠", "s"),
    ];
    let courts = [
        ("jack", "V", "V"),
        ("knight", "C", "C"),
        ("queen", "D", "D"),
        ("king", "R", "R"),
    ];
    let mut ranks = numbers(10);
    ranks.extend(labels(&courts));

    let mut builder = Deck::builder("tarot-78", 1);
    builder
        .attribute("suit", labels(&suits))
        .attribute("rank", ranks.clone())
        .attribute("trump", numbers(21));
    for (suit, symbol, code) in &suits {
        for rank in &ranks {
            let label = Label::new(
                format!("{} of {suit}", rank.name()),
                format!("{}{symbol}", rank.symbol()),
                format!("{}{code}", rank.code()),
            );
            builder.card(label, 1, &[("suit", suit), ("rank", rank.name())]);
        }
    }
    for i in 1..=21 {
        let label = Label::new(format!("trump {i}"), format!("★{i}"), format!("T{i}"));
        builder.card(label, 1, &[("trump", &i.to_string())]);
    }
    builder.card(Label::new("excuse", "☆", "E"), 1, &[]);
    let deck = builder.build().unwrap();

    let expected = Expected {
        types: 78,
        cards: 78,
        attributes: &[
            ("suit", &[14; 4], 22),
            ("rank", &[4; 14], 22),
            ("trump", &[1; 21], 57),
        ],
    };
    check_deck(&deck, &expected);
    for attribute in ["suit", "rank", "trump"] {
        assert_eq!(value(&deck, "E", attribute), None);
    }
}

/// 144 tiles, most of them four times, and the flowers and seasons once.
#[test]
fn mahjong_set() {
    let suits = [
        ("dots", 0x1F019, "d"),
        ("bamboos", 0x1F010, "b"),
        ("characters", 0x1F007, "c"),
    ];
    let winds = [
        ("east", "🀀", "E"),
        ("south", "🀁", "S"),
        ("west", "🀂", "W"),
        ("north", "🀃", "N"),
    ];
    let dragons = [
        ("red", "🀄", "Dr"),
        ("green", "🀅", "Dg"),
        ("white", "🀆", "Dw"),
    ];
    let flowers = [
        ("plum", "🀢", "F1"),
        ("orchid", "🀣", "F2"),
        ("bamboo plant", "🀤", "F3"),
        ("chrysanthemum", "🀥", "F4"),
    ];
    let seasons = [
        ("spring", "🀦", "S1"),
        ("summer", "🀧", "S2"),
        ("autumn", "🀨", "S3"),
        ("winter", "🀩", "S4"),
    ];
    let tile = |first: u32, i: u32| char::from_u32(first + i).unwrap().to_string();

    let mut builder = Deck::builder("mahjong-144", 1);
    builder
        .attribute(
            "suit",
            suits.map(|(name, first, code)| Label::new(name, tile(first, 0), code)),
        )
        .attribute("number", numbers(9))
        .attribute("wind", labels(&winds))
        .attribute("dragon", labels(&dragons))
        .attribute("flower", labels(&flowers))
        .attribute("season", labels(&seasons));
    for (suit, first, code) in suits {
        for i in 0..9 {
            let number = (i + 1).to_string();
            let label = Label::new(
                format!("{number} of {suit}"),
                tile(first, i),
                format!("{number}{code}"),
            );
            builder.card(label, 4, &[("suit", suit), ("number", &number)]);
        }
    }
    let others: [(&str, &Texts, usize); 4] = [
        ("wind", &winds, 4),
        ("dragon", &dragons, 4),
        ("flower", &flowers, 1),
        ("season", &seasons, 1),
    ];
    for (attribute, texts, copies) in others {
        for &(name, symbol, code) in texts {
            let label = Label::new(format!("{name} {attribute}"), symbol, code);
            builder.card(label, copies, &[(attribute, name)]);
        }
    }
    let deck = builder.build().unwrap();

    let expected = Expected {
        types: 42,
        cards: 144,
        attributes: &[
            ("suit", &[36; 3], 36),
            ("number", &[12; 9], 36),
            ("wind", &[4; 4], 128),
            ("dragon", &[4; 3], 132),
            ("flower", &[1; 4], 140),
            ("season", &[1; 4], 140),
        ],
    };
    check_deck(&deck, &expected);
    assert_eq!(value(&deck, "E", "suit"), None);
    assert_eq!(deck.copies(deck.parse("🀀").unwrap()), 4);
    assert_eq!(deck.copies(deck.parse("plum flower").unwrap()), 1);
}

/// No suit and no rank, and two values of the same kind on every tile.
#[test]
fn domino_set() {
    let ends = || (0..=6).map(|i| Label::new(i.to_string(), i.to_string(), i.to_string()));
    let mut builder = Deck::builder("domino-28", 1);
    builder
        .attribute("low end", ends())
        .attribute("high end", ends());
    for low in 0..=6u32 {
        for high in low..=6 {
            let text = format!("{low}-{high}");
            let symbol = char::from_u32(0x1F031 + 7 * low + high).unwrap();
            let label = Label::new(format!("{low} and {high}"), symbol, text);
            let (low, high) = (low.to_string(), high.to_string());
            builder.card(label, 1, &[("low end", &low), ("high end", &high)]);
        }
    }
    let deck = builder.build().unwrap();

    let expected = Expected {
        types: 28,
        cards: 28,
        attributes: &[
            ("low end", &[7, 6, 5, 4, 3, 2, 1], 0),
            ("high end", &[1, 2, 3, 4, 5, 6, 7], 0),
        ],
    };
    check_deck(&deck, &expected);

    // What a domino game asks: which tiles can be laid next to a five?
    let ends: Vec<_> = deck.attributes().collect();
    let fitting = deck.cards().filter(|&tile| {
        ends.iter()
            .any(|&end| deck.value(tile, end).is_some_and(|v| v.index() == 5))
    });
    assert_eq!(fitting.count(), 7);
}
