//! Kuhn poker and Leduc hold'em against lists that were derived from the two
//! papers by hand and by a program that shares nothing with this library.
//!
//! - Kuhn, "A simplified two-person poker" (1950): 30 histories, 12 situations
//!   a seat can tell apart, and the value -1/18.
//! - Southey et al., "Bayes' Bluff" (2005): 5,520 histories and 936 situations.
//!
//! `data/FORMAT.md` explains the lists. Where a paper is silent, they cite one
//! of our own choices:
//!
//! - KL-1: equal hands share the pot.
//! - KL-2: the first seat opens both rounds.
//! - KL-3: no folding while there is nothing to call.
//! - KL-4: a pair with the board beats any other card, then the higher rank
//!   wins. Suits never count.
//! - KL-5: jack, queen, king are Kuhn's 1, 2, 3.
//! - KL-6: the opening bet is the first of the two raises.
//!
//! Never change a list so that a game passes. If a game and a list disagree,
//! the paper decides.

mod runner;
mod stand_in;

use cardshark_core::game::Game;
use cardshark_games::small_poker::{self, SmallPoker};
use runner::{lines, Checked, Paper, Runner};
use stand_in::{Mistake, StandIn};

const KUHN: Paper = Paper {
    histories: include_str!("data/kuhn_histories.jsonl"),
    information_sets: include_str!("data/kuhn_information_sets.jsonl"),
    scenarios: include_str!("data/kuhn_scenarios.jsonl"),
    value: Some(include_str!("data/kuhn_value.json")),
    words: ["pass", "pass", "bet", "bet", "raise"],
};
const LEDUC: Paper = Paper {
    histories: include_str!("data/leduc_histories.jsonl"),
    information_sets: include_str!("data/leduc_information_sets.jsonl"),
    scenarios: include_str!("data/leduc_scenarios.jsonl"),
    value: None,
    words: ["fold", "call", "call", "raise", "raise"],
};

fn compare(game: &impl Game, paper: &Paper) -> [Checked; 4] {
    Runner { game, paper }.all()
}

#[test]
fn the_lists_are_complete() {
    let sizes = |paper: &Paper| {
        [paper.histories, paper.information_sets, paper.scenarios].map(|file| lines(file).len())
    };
    assert_eq!(sizes(&KUHN), [30, 12, 28]);
    assert_eq!(sizes(&LEDUC), [5_520, 936, 39]);
}

#[test]
fn kuhn_poker_agrees_with_the_paper() {
    let game = SmallPoker::new(&small_poker::kuhn().default_variant());
    assert_eq!(compare(&game, &KUHN), [const { Ok(()) }; 4]);
}

#[test]
fn leduc_holdem_agrees_with_the_paper() {
    let game = SmallPoker::new(&small_poker::leduc().default_variant());
    assert_eq!(compare(&game, &LEDUC), [const { Ok(()) }; 4]);
}

#[test]
fn a_right_game_passes() {
    assert_eq!(compare(&StandIn::kuhn(None), &KUHN), [const { Ok(()) }; 4]);
    assert_eq!(
        compare(&StandIn::leduc(None), &LEDUC),
        [const { Ok(()) }; 4]
    );
}

/// Each mistake, and how the histories, the information sets, the scenarios and
/// the value report it. An empty text: this check cannot see the mistake.
#[rustfmt::skip]
const KUHN_MISTAKES: [(Mistake, [&str; 4]); 6] = [
    (Mistake::AnteOfTwo, ["the returns: [-2, 2] in the game, [-1, 1] in the list", "", "K-03", "gamma \"0\": (-7, 54) in the game, (-1, 18) in the list"]),
    (Mistake::OneRaiseMore, ["after 'J Q pass bet': the legal actions", "seat 2 with Q sees bet: the legal actions", "K-05", ""]),
    (Mistake::UnevenDeal, ["the cards: (1, 4) in the game, (1, 6) in the list", "", "K-01", "'J Q pass pass': (1, 4)"]),
    (Mistake::RefusalChangesState, ["the refused 'fold' changed the state", "", "K-22", ""]),
    (Mistake::AnybodyMayMove, ["seat 2 may", "", "", ""]),
    (Mistake::SeatSeesOtherHand, ["the hand of seat 1", "J K: seat 1 sees something it must not know", "K-25", ""]),
];
#[rustfmt::skip]
const LEDUC_MISTAKES: [(Mistake, [&str; 4]); 8] = [
    (Mistake::TiesToFirstSeat, ["the returns: [1, -1] in the game, [0, 0] in the list", "", "L-25", ""]),
    (Mistake::OneRaiseMore, ["call raise raise': the legal actions", "call raise raise: the legal actions", "L-08", ""]),
    (Mistake::LastSeatOpensRoundTwo, ["the seat to act: 2 in the game, 1 in the list", "is not in the list", "L-15", ""]),
    (Mistake::FoldAlwaysAccepted, ["seat 1 may fold", "", "L-05", ""]),
    (Mistake::SuitsNotShown, ["the hand of seat", "the seat cannot tell", "L-37", ""]),
    (Mistake::FoldedHandShown, ["fold': seat 1 is told", "", "", ""]),
    (Mistake::HandsNeverShown, ["call': seat 1 is told", "", "", ""]),
    (Mistake::CheckIsCalledCall, ["", "'call' is the wrong word here", "", ""]),
];

fn assert_named(mistake: Mistake, found: &[Checked; 4], expected: [&str; 4]) {
    for (found, expected) in found.iter().zip(expected) {
        let text = found.as_ref().err().map_or("", String::as_str);
        let named = text.contains(expected) && text.is_empty() == expected.is_empty();
        assert!(named, "{mistake:?}: '{expected}' is not in '{text}'");
    }
}

#[test]
fn every_planted_mistake_is_named() {
    for (mistake, expected) in KUHN_MISTAKES {
        assert_named(
            mistake,
            &compare(&StandIn::kuhn(Some(mistake)), &KUHN),
            expected,
        );
    }
    for (mistake, expected) in LEDUC_MISTAKES {
        assert_named(
            mistake,
            &compare(&StandIn::leduc(Some(mistake)), &LEDUC),
            expected,
        );
    }
}
