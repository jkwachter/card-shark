//! The hardest situations for the game trait, played through it: seats that
//! choose cards for each other at the same time (Hearts), a player who moves
//! for another seat (Bridge), and a deck that breaks the habits of the French
//! one (Fool's Tricks).
//!
//! Hearts and Bridge are sketches. Their scoring is not the real one, and each
//! goes once the real game gives the same expected views. Fool's Tricks is a
//! whole game and stays: it shows that the core can carry one with another deck.

#[path = "../decks/checks.rs"]
mod checks;
#[path = "../decks/invented.rs"]
mod invented;

mod bridge;
mod expected;
mod faults;
mod fools_scenes;
mod fools_tricks;
mod hearts;
mod rebuild;
mod views;

use cardshark_core::game::{Action, Actor, Game, Seat};
use cardshark_core::view::{SeatView, Viewer};

/// Whole numbers below n that look random (SplitMix64). Good enough for tests.
fn numbers(mut seed: u64) -> impl FnMut(usize) -> usize {
    move |n| {
        seed = seed.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = seed;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        let n = u64::try_from(n).unwrap();
        usize::try_from((z ^ (z >> 31)) % n).unwrap()
    }
}

fn view_of<G: Game>(game: &G, state: &G::State, viewer: Viewer) -> SeatView {
    let mut view = SeatView::new();
    view.fill(game, state, viewer);
    view
}

fn deal<G: Game>(game: &G, state: &mut G::State, cards: impl IntoIterator<Item = usize>) {
    for card in cards {
        let dealt = game.apply(state, Actor::Chance, Action::new(card));
        assert!(dealt.is_ok(), "card {card} cannot be dealt");
    }
}

fn act<G: Game>(game: &G, state: &mut G::State, seat: usize, action: usize) {
    let done = game.apply(state, Actor::Seat(Seat::new(seat)), Action::new(action));
    assert!(done.is_ok(), "seat {seat} may not do {action} in {state:?}");
}

/// Four hands of cards as bits, for decks in which no card comes twice.
fn bits(set: u64) -> impl Iterator<Item = usize> + Clone {
    (0..64).filter(move |i| set >> i & 1 == 1)
}
