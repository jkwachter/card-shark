//! Deals that must never change. They were written by a separate program in
//! another language, from the text of the random-number contract. If this test
//! fails, the fault is in the code, not in the file: another deal for the same
//! seed needs a new contract number and a new major version.

use cardshark_core::cards::Deck;
use cardshark_core::rng::{GameAddress, Origin, RootKey};
use cardshark_games::decks;

const DEALS: &str = include_str!("../deals.v1.txt");

/// Deals the first `n` cards of a shuffle and returns their codes.
fn deal(deck: &Deck, game: GameAddress, shuffle: u32, n: usize) -> Vec<&str> {
    let mut left: Vec<u32> = deck
        .card_types()
        .map(|card| u32::try_from(deck.copies(card)).unwrap())
        .collect();
    let mut draws = game.shuffle(shuffle).draws();
    let mut cards = vec![];
    for _ in 0..n {
        let place = draws.choose(left.iter().copied());
        left[place] -= 1;
        cards.push(deck.label(deck.card_type(place).unwrap()).code());
    }
    cards
}

#[test]
fn old_seeds_deal_the_old_cards() {
    let mut deals = 0;
    for line in DEALS.lines().filter(|line| !line.starts_with('#')) {
        let (address, cards) = line.split_once(": ").unwrap();
        let cards: Vec<&str> = cards.split(' ').collect();
        let (id, numbers) = address.split_once(' ').unwrap();
        let numbers: Vec<u64> = numbers.split(' ').map(|n| n.parse().unwrap()).collect();
        let [seed, origin, env, game, shuffle] = numbers[..] else {
            panic!("five numbers are expected in {line:?}");
        };
        let deck = match id {
            "kuhn-3" => decks::kuhn_3(),
            "leduc-6" => decks::leduc_6(),
            "french-52" => decks::french_52(),
            _ => panic!("no deck {id:?}"),
        };
        let origin = match origin {
            1 => Origin::Training,
            2 => Origin::Evaluation,
            3 => Origin::Benchmark,
            4 => Origin::Lobby,
            5 => Origin::Test,
            _ => panic!("no origin {origin}"),
        };
        let env = env.try_into().unwrap();
        let game = GameAddress::new(RootKey::from_seed(seed), origin, env, game).unwrap();
        let shuffle = shuffle.try_into().unwrap();
        assert_eq!(deal(&deck, game, shuffle, cards.len()), cards, "{address}");
        deals += 1;
    }
    assert_eq!(deals, 36);
}
