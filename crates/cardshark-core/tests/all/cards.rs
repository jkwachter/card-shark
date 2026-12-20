//! What a deck definition accepts, refuses and promises. Complete decks are
//! tested in `cardshark-games`, which is where the first real ones live.

use cardshark_core::cards::{Deck, DeckBuilder, Label};

fn label(text: &str) -> Label {
    Label::new(text, text, text)
}

/// A valid definition, to be spoiled in one place by each test.
fn valid() -> DeckBuilder {
    let mut builder = Deck::builder("test-deck", 2);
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
    assert!(error.to_string().starts_with("the definition of deck "));
    for problem in expected {
        assert!(error.to_string().contains(problem));
    }
}

#[test]
fn a_valid_definition_is_accepted() {
    let deck = valid().build().unwrap();
    assert_eq!((deck.id(), deck.version()), ("test-deck", 2));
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
fn too_many_copies_are_refused() {
    assert!(valid().card(label("z"), 65_535, &[]).build().is_ok());
    assert_refused(
        valid().card(label("z"), 65_536, &[]),
        &["card 2 (\"z\") has 65536 copies; the limit is 65535"],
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
fn a_name_or_code_never_stands_for_two_cards() {
    // `valid` has the cards (red one, R1, r1) and (star, *, x). A clash counts
    // whatever the text is on the other card, also if it is its symbol.
    for (label, text, owner) in [
        (Label::new("red one", "n", "n"), "red one", 0),
        (Label::new("n", "n", "r1"), "r1", 0),
        (Label::new("x", "n", "m"), "x", 1),
        (Label::new("n", "x", "n"), "x", 1),
        (Label::new("*", "n", "n"), "*", 1),
        (Label::new("n", "n", "*"), "*", 1),
    ] {
        let problem = format!("card 2: the text {text:?} already belongs to card {owner}");
        assert_refused(valid().card(label, 1, &[]), &[&problem]);
    }
}

#[test]
fn cards_that_look_alike_may_share_a_symbol() {
    let deck = valid()
        .card(Label::new("second star", "*", "y"), 1, &[])
        .card(Label::new("third star", "*", "z"), 1, &[])
        .build()
        .unwrap();
    for (text, index) in [("star", 1), ("x", 1), ("second star", 2), ("y", 2)] {
        assert_eq!(deck.parse(text).unwrap().index(), index);
    }
    assert_eq!(
        deck.parse("*").unwrap_err().to_string(),
        "several cards of deck \"test-deck\" have the symbol \"*\"; \
         expected one of their codes: x y z"
    );
}

#[test]
fn attribute_values_that_look_alike_are_refused() {
    let dots = [Label::new("red", "●", "r"), Label::new("blue", "●", "b")];
    assert_refused(
        valid().attribute("dot", dots),
        &["\"dot\" value 1: the text \"●\" already belongs to \"dot\" value 0"],
    );
}

#[test]
fn spelling_is_exact_down_to_capital_letters() {
    let pair = || [label("c1"), label("C1")];
    let mut builder = Deck::builder("case", 1);
    builder.attribute("kind", pair());
    for label in pair() {
        builder.card(label, 1, &[]);
    }
    let deck = builder.build().unwrap();
    let kind = deck.attribute_named("kind").unwrap();
    for (i, code) in ["c1", "C1"].into_iter().enumerate() {
        assert_eq!(deck.parse(code).unwrap().index(), i);
        assert_eq!(deck.value_named(kind, code).unwrap().index(), i);
    }
    // Without a twin, the wrong case is unknown, not corrected.
    assert!(valid().build().unwrap().parse("X").is_err());
    assert_eq!(deck.attribute_named("Kind"), None);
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
    for name in [" size", "size ", "si\nze"] {
        assert!(valid().attribute(name, [label("x")]).build().is_err());
    }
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

/// The last value of the last attribute arrives at its card. If one more were
/// accepted, a card would lose its value without a word.
#[test]
fn the_longest_lists_of_an_attribute_fit_and_one_more_is_refused() {
    let long = |attributes: usize, values: usize| {
        let mut builder = Deck::builder("long", 1);
        for i in 0..attributes {
            let values = (0..values).map(|v| label(&v.to_string()));
            builder.attribute(format!("a{i}"), values);
        }
        let (name, value) = (format!("a{}", attributes - 1), (values - 1).to_string());
        builder.card(label("c"), 1, &[(&name, &value)]);
        builder
    };
    for (fits, too_long, what) in [
        ((65_536, 1), (65_537, 1), "attributes"),
        ((1, 65_536), (1, 65_537), "values of \"a0\""),
    ] {
        let deck = long(fits.0, fits.1).build().unwrap();
        let last = deck.attributes().next_back().unwrap();
        let value = deck.value(deck.parse("c").unwrap(), last).unwrap();
        assert_eq!(value.index(), fits.1 - 1);
        let problem = format!("65537 {what} are too many; the limit is 65536");
        assert_refused(&long(too_long.0, too_long.1), &[&problem]);
    }
}

#[test]
fn an_error_lists_at_most_a_hundred_codes() {
    for (cards, end) in [(100, " 98 99"), (102, " 98 99 and 2 more")] {
        let mut builder = Deck::builder("many", 1);
        for i in 0..cards {
            builder.card(label(&i.to_string()), 1, &[]);
        }
        let error = builder.build().unwrap().parse("?").unwrap_err();
        assert!(error.to_string().ends_with(end), "{error}");
    }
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
