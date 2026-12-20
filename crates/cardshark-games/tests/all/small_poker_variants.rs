//! Kuhn poker and Leduc hold'em as documented: defaults, refusals, metadata.

use cardshark_core::variant::{Metadata, Payoff, Value};
use cardshark_games::small_poker::{kuhn, leduc, metadata};

#[test]
fn the_defaults_are_the_games_of_the_papers() {
    let one = Value::Number;
    let list = |numbers: &[i64]| Value::Numbers(numbers.to_vec());
    for (schema, id, values) in [
        (
            kuhn(),
            "kuhn",
            [one(2), one(3), one(1), one(1), list(&[1]), list(&[1])],
        ),
        (
            leduc(),
            "leduc",
            [one(2), one(3), one(2), one(1), list(&[2, 4]), list(&[2, 2])],
        ),
    ] {
        let names = [
            "players",
            "ranks",
            "suits",
            "ante",
            "raise_sizes",
            "raise_caps",
        ];
        let variant = schema.default_variant();
        assert_eq!(variant.game(), id);
        let found: Vec<_> = variant.values().collect();
        let expected: Vec<_> = names.into_iter().zip(&values).collect();
        assert_eq!(found, expected);
    }
}

#[test]
fn other_members_of_the_family_are_refused_for_now() {
    let refused = |name, value| {
        let error = leduc().variant(&[(name, value)]).unwrap_err();
        error.to_string()
    };
    assert_eq!(
        refused("players", Value::Number(3)),
        "\"leduc\" cannot be played like this:\n\
         - option \"players\" = 3 is not supported yet; leave it at 2"
    );
    assert_eq!(
        refused("raise_caps", Value::Numbers(vec![2, 5])),
        "\"leduc\" cannot be played like this:\n\
         - option \"raise_caps\" is [2, 5], but must be a list of 1 to 4 whole numbers, each from 1 to 4; \
         for now, only [2, 2] is supported"
    );
}

#[test]
fn metadata_of_the_defaults() {
    let expected = |deck: &str, most_paid: i64, legal, decisions, chance| Metadata {
        deck: (deck.into(), 1),
        seats: 2,
        action_version: 1,
        payoff: Payoff::ZeroSum,
        return_scale: 1,
        return_bounds: vec![-most_paid..=most_paid; 2],
        most_legal_actions: legal,
        most_decisions: decisions,
        most_chance_actions: chance,
    };
    // Kuhn, p. 98: payoffs of 1 and 2. Leduc: 1 + 2 × 2 + 2 × 4 = 13.
    let found = [kuhn(), leduc()].map(|schema| metadata(&schema.default_variant()));
    assert_eq!(found[0], expected("kuhn-3", 2, 2, 3, 2));
    assert_eq!(found[1], expected("leduc-6", 13, 3, 8, 3));
}
