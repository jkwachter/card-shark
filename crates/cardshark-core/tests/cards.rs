//! What a deck definition accepts, refuses and promises. Complete decks are
//! tested in `cardshark-games`, which is where the first real ones live.

use cardshark_core::cards::{Deck, DeckBuilder, Label};

fn label(text: &str) -> Label {
    Label::new(text, text, text)
}

/// A valid definition, to be spoiled in one place by each test.
fn valid() -> DeckBuilder {
    let mut builder = Deck::builder("test-deck", 1);
    builder
        .attribute(
            "colour",
            [Label::new("red", "R", "r"), Label::new("blue", "B", "b")],
        )
        .card(Label::new("red one", "R1", "r1"), 2, &[("colour", "red")])
        .card(Label::new("star", "*", "x"), 1, &[]);
    builder
}

#[track_caller]
fn assert_refused(builder: &DeckBuilder, expected: &[&str]) {
    let error = builder.build().expect_err("this definition is not valid");
    assert_eq!(error.problems(), expected);
    for problem in expected {
        assert!(error.to_string().contains(problem));
    }
}

#[test]
fn a_valid_definition_is_accepted() {
    let deck = valid().build().unwrap();
    assert_eq!((deck.id(), deck.version()), ("test-deck", 1));
    assert_eq!((deck.type_count(), deck.card_count()), (2, 3));
}

#[test]
fn identity_is_checked() {
    for id in ["", "Test", "two words", "käse", "a_b"] {
        let mut builder = Deck::builder(id, 1);
        builder.card(label("a"), 1, &[]);
        assert_refused(&builder, &["the id must consist of a-z, 0-9 and hyphens"]);
    }
    let mut builder = Deck::builder("a", 0);
    builder.card(label("a"), 1, &[]);
    assert_refused(&builder, &["versions start at 1, not at 0"]);
}

#[test]
fn a_deck_without_cards_is_refused() {
    assert_refused(&Deck::builder("a", 1), &["the deck has no cards"]);
}

#[test]
fn zero_copies_are_refused() {
    assert_refused(
        valid().card(label("z"), 0, &[]),
        &["card 2 (\"z\") has 0 copies; leave it out instead"],
    );
}

#[test]
fn unusable_texts_are_refused() {
    for name in ["", " a", "a ", "a\nb"] {
        assert_refused(
            valid().card(Label::new(name, "S", "S"), 1, &[]),
            &[&format!(
                "card 2: the name {name:?} must be text without control characters \
                 and without white space at either end"
            )],
        );
    }
    for symbol in ["", "a b", "\u{7}"] {
        assert_refused(
            valid().card(Label::new("n", symbol, "n"), 1, &[]),
            &[&format!(
                "card 2: the symbol {symbol:?} must be text without white space"
            )],
        );
    }
    for code in ["", "a b", "♠"] {
        assert_refused(
            valid().card(Label::new("n", "n", code), 1, &[]),
            &[&format!(
                "card 2: the code {code:?} must be printable ASCII without spaces"
            )],
        );
    }
}

#[test]
fn a_text_never_stands_for_two_cards() {
    // The new card's name is the old card's code, and so on: every text can be
    // used to look a card up, so a clash between any two of them counts.
    assert_refused(
        valid().card(Label::new("x", "R1", "red"), 1, &[]),
        &[
            "card 2: the text \"x\" already belongs to card 1",
            "card 2: the text \"R1\" already belongs to card 0",
        ],
    );
}

#[test]
fn attributes_are_checked() {
    assert_refused(
        valid().attribute("colour", [label("x")]),
        &["the attribute \"colour\" is defined twice"],
    );
    assert_refused(
        valid().attribute("size", []),
        &["the attribute \"size\" has no values"],
    );
    assert_refused(
        valid().attribute("size", [label("x"), label("x")]),
        &["\"size\" value 1: the text \"x\" already belongs to \"size\" value 0"],
    );
    assert_refused(
        valid().attribute("", [label("x")]),
        &[
            "the attribute name \"\" must be text without control characters \
           and without white space at either end",
        ],
    );
}

#[test]
fn values_of_cards_are_checked() {
    let mut builder = valid();
    builder.card(
        label("z"),
        1,
        &[
            ("size", "big"),
            ("colour", "green"),
            ("colour", "red"),
            ("colour", "b"),
        ],
    );
    assert_refused(
        &builder,
        &[
            "card 2 (\"z\"): the deck defines no attribute \"size\"",
            "card 2 (\"z\"): \"colour\" has no value \"green\"",
            "card 2 (\"z\"): \"colour\" is given twice",
        ],
    );
}

#[test]
fn an_unknown_text_is_answered_with_what_was_expected() {
    let error = valid().build().unwrap().parse("r2").unwrap_err();
    assert_eq!(
        error.to_string(),
        "\"r2\" is no card of deck \"test-deck\"; expected the name, symbol or code \
         of one, in exact spelling. Codes: r1 x"
    );
}

#[test]
fn a_deck_may_have_no_attributes() {
    let deck = Deck::builder("pictures", 1)
        .card(label("owl"), 1, &[])
        .card(label("fox"), 1, &[])
        .build()
        .unwrap();
    assert_eq!(deck.attributes().count(), 0);
    assert_eq!(deck.parse("fox").unwrap().index(), 1);
}

#[test]
fn values_of_different_attributes_are_never_equal() {
    // As on a domino: two attributes with the same list of values.
    let ends = || [label("0"), label("1")];
    let deck = Deck::builder("tiles", 1)
        .attribute("left", ends())
        .attribute("right", ends())
        .card(label("1-1"), 1, &[("left", "1"), ("right", "1")])
        .build()
        .unwrap();
    let card = deck.parse("1-1").unwrap();
    let values: Vec<_> = deck
        .attributes()
        .map(|end| deck.value(card, end).unwrap())
        .collect();
    assert_ne!(values[0], values[1]);
    // The game can still compare them, by number.
    assert_eq!(values[0].index(), values[1].index());
    assert_eq!(deck.attribute_name(values[1].attribute()), "right");
}

/// Numbers beyond 255 and beyond 65,535 must not wrap around anywhere.
#[test]
fn large_decks_keep_their_numbers() {
    let mut builder = Deck::builder("large", 1);
    builder.attribute("number", (0..1000).map(|i| label(&i.to_string())));
    for i in 0..1000 {
        let code = format!("c{i}");
        builder.card(label(&code), 1000, &[("number", &i.to_string())]);
    }
    let deck = builder.build().unwrap();
    assert_eq!(deck.card_count(), 1_000_000);
    assert_eq!(deck.cards().count(), 1_000_000);
    let number = deck.attribute_named("number").unwrap();
    for (i, card) in deck.card_types().enumerate() {
        assert_eq!(card.index(), i);
        assert_eq!(deck.card_type(i), Some(card));
        assert_eq!(deck.parse(&format!("c{i}")).unwrap(), card);
        assert_eq!(deck.value(card, number).unwrap().index(), i);
    }
}

#[test]
fn the_largest_deck_fits_and_one_more_is_refused() {
    let mut builder = Deck::builder("full", 1);
    for i in 0..=u16::MAX {
        builder.card(label(&i.to_string()), 1, &[]);
    }
    let deck = builder.build().unwrap();
    assert_eq!(deck.card_types().next_back().unwrap().index(), 65_535);
    assert_eq!(deck.card_type(65_536), None);
    builder.card(label("extra"), 1, &[]);
    assert_refused(
        &builder,
        &["65537 card types are too many; the limit is 65536"],
    );
}

#[test]
#[should_panic(expected = "has no attribute 1")]
fn an_attribute_the_deck_does_not_have_is_not_answered() {
    let other = valid().attribute("size", [label("big")]).build().unwrap();
    let size = other.attribute_named("size").unwrap();
    let deck = valid().build().unwrap();
    deck.value(deck.card_type(0).unwrap(), size);
}

#[test]
fn a_deck_can_be_shared_between_threads() {
    fn check<T: Send + Sync + 'static>() {}
    check::<Deck>();
}
