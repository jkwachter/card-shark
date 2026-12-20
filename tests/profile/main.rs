//! Does random play in the batch engine have the probabilities that it should?
//!
//! Other tests show that the rules are right, that deals are fair, and that the
//! batch plays the same games as the plain `play`. This one looks at the whole:
//! it plays a million games and compares how often each play came with its exact
//! probability. It finds choices that are clearly uneven or depend on the cards, and
//! many tables that share their games.
//!
//! It does not notice games that depend on each other while each play stays as
//! frequent as it should be: a first action that takes turns from game to game,
//! or a single pair of tables that shares its games. The tests of
//! `cardshark-batch` find these, because they compare every game with `play`.
//! Nor does it reliably notice a small unevenness, or a fault in a situation that
//! is rare.
//!
//! To see exact and observed values side by side:
//!
//! ```text
//! cargo test --release -p cardshark-batch --test profile -- --nocapture --test-threads=1
//! ```

mod exact;
mod plan;

use cardshark_batch::{one_seed, Batch, Rows};
use cardshark_core::game::Place;
use cardshark_core::rng::Origin;
use cardshark_core::variant::Schema;
use cardshark_core::view::{Encoder, EventKind, Knowledge, Viewer};
use cardshark_games::small_poker::{kuhn, leduc, SmallPoker};

use exact::{Exact, KUHN_LIST, LEDUC_LIST, NONE, STORY};
use plan::{Limits, Plan, FAULTY, KUHN, LEDUC, REVIEW, ROUTINE, TABLES};

const GAMES: [(&str, Plan); 2] = [("Kuhn", KUHN), ("Leduc", LEDUC)];

/// Writes a game as [`exact`] does: own card, open card, then the moves.
struct Story;

impl Encoder<SmallPoker> for Story {
    fn version(&self) -> u32 {
        1
    }
    fn shape(&self) -> &[usize] {
        &[STORY]
    }
    fn encode(&self, _: &SmallPoker, known: &Knowledge, out: &mut [f32]) {
        out.fill(NONE);
        let Viewer::Seat(seat) = known.viewer() else {
            panic!("only seats look");
        };
        let number = |index: usize| f32::from(u8::try_from(index).expect("small"));
        let mut places = known.places();
        let own = places.nth(Place::hand_of(seat).index()).expect("a hand");
        out[0] = number(own.shown[0].index());
        // After two hands and the stock. Kuhn has no board.
        let board = known.places().nth(3).and_then(|b| b.shown.first().copied());
        out[1] = board.map_or(NONE, |card| number(card.index()));
        let moves = known
            .events()
            .filter(|e| e.head.kind == EventKind::Named(0));
        for (out, event) in out[2..].iter_mut().zip(moves) {
            *out = number(event.head.action.expect("a move is an action").index());
        }
    }
}

/// Mistakes on purpose. Each must be found, or the test proves nothing.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Fault {
    None,
    /// Seat 0 gets the first card of the deck twice as often as any other.
    LoadedCard,
    /// Every table plays the games of table 0.
    OneStream,
    /// The first action follows from the card.
    ActionFromCard,
}

/// Plays `games` games at each table and counts how often each play came.
fn observe(schema: &Schema, exact: &Exact, seed: u64, games: u64, fault: Fault) -> Vec<u32> {
    let mut counters = one_seed(seed, Origin::Training, 0..TABLES);
    if fault == Fault::OneStream {
        counters = counters
            .iter()
            .flat_map(|_| one_seed(seed, Origin::Training, 0..1))
            .collect();
    }
    let game = SmallPoker::new(&schema.default_variant());
    let mut batch = Batch::new(game, Story, counters, &[]).unwrap();
    let mut rows = batch.rows();
    let mut actions = vec![0; rows.seats.len()];
    batch.observe(&mut rows.out()).unwrap();
    let mut counts = vec![0; exact.plays.len()];
    let mut unfinished = TABLES;
    while unfinished > 0 {
        batch.random_actions(&mut actions).unwrap();
        if fault == Fault::ActionFromCard {
            follow_the_card(&rows, &mut actions);
        }
        let playing: Vec<u64> = (0..actions.len()).map(|t| batch.number(t).game).collect();
        batch.step(&actions, &mut rows.out()).unwrap();
        for (table, &number) in playing.iter().enumerate() {
            if !rows.done[table] || number >= games {
                continue;
            }
            unfinished -= u32::from(number + 1 == games);
            let seen = &rows.finals.as_ref().unwrap()[table * 2 * STORY..][..2 * STORY];
            let play = exact.find(seen).expect("a play of the list");
            assert_eq!(rows.returns[table * 2..][..2], exact.plays[play].returns);
            // Leaving out every second game with other cards doubles this one.
            if fault != Fault::LoadedCard || seen[0] == 0.0 || number % 2 == 0 {
                counts[play] += 1;
            }
        }
    }
    counts
}

fn follow_the_card(rows: &Rows, actions: &mut [i64]) {
    for (seen, action) in rows.observations.chunks(STORY).zip(actions) {
        if seen[2] == NONE {
            *action = if seen[0] % 2.0 == 0.0 { 1 } else { 3 }; // check, bet
        }
    }
}

/// The distance of the counts from what the probabilities let expect.
fn chi_square(counts: &[u32], probabilities: &[f64], limits: Limits) -> f64 {
    assert_eq!(probabilities.len(), limits.categories);
    let games: f64 = counts.iter().copied().map(f64::from).sum();
    let parts = counts.iter().zip(probabilities).map(|(&count, p)| {
        let expected = games * p;
        (f64::from(count) - expected).powi(2) / expected
    });
    parts.sum()
}

/// Chi-square by play and by history.
fn distances(exact: &Exact, plan: &Plan, counts: &[u32]) -> [f64; 2] {
    let plays: Vec<f64> = exact.plays.iter().map(|play| play.probability).collect();
    let mut histories = vec![(0, 0.0); exact.histories.len()];
    for (play, &count) in exact.plays.iter().zip(counts) {
        histories[play.history].0 += count;
        histories[play.history].1 += play.probability;
    }
    let (by_history, p): (Vec<u32>, Vec<f64>) = histories.into_iter().unzip();
    [
        chi_square(counts, &plays, plan.plays),
        chi_square(&by_history, &p, plan.histories),
    ]
}

/// Which tests, by play and by history, accuse the engine: they fail with the
/// first seed, and again with the second.
fn accused(name: &str, plan: &Plan, seeds: [u64; 2], games: u64, fault: Fault) -> [bool; 2] {
    let (schema, exact) = match name {
        "Kuhn" => (kuhn(), exact::of(KUHN_LIST)),
        _ => (leduc(), exact::of(LEDUC_LIST)),
    };
    let run = |seed, limits: [f64; 2]| {
        let counts = observe(schema, &exact, seed, games, fault);
        let found = distances(&exact, plan, &counts);
        println!("\n{name}, seed {seed}, fault {fault:?}");
        println!(
            "  chi-square by play    {:9.2}, limit {}",
            found[0], limits[0]
        );
        println!(
            "  chi-square by history {:9.2}, limit {}",
            found[1], limits[1]
        );
        if fault == Fault::None {
            exact.print_beside(&counts);
        }
        [found[0] > limits[0], found[1] > limits[1]]
    };
    let first = run(seeds[0], [plan.plays.first, plan.histories.first]);
    if first == [false; 2] {
        return first;
    }
    let second = run(seeds[1], [plan.plays.repeat, plan.histories.repeat]);
    [first[0] && second[0], first[1] && second[1]]
}

#[test]
#[cfg_attr(debug_assertions, ignore = "it takes minutes in debug")]
fn random_play_has_the_exact_probabilities() {
    for (name, plan) in GAMES {
        let found = accused(name, &plan, plan.routine, ROUTINE, Fault::None);
        assert_eq!(found, [false; 2], "{name}: by play, by history");
    }
}

#[test]
#[ignore = "six million games, for a review of the engine"]
fn random_play_has_the_exact_probabilities_in_six_million_games() {
    for (name, plan) in GAMES {
        let found = accused(name, &plan, plan.review, REVIEW, Fault::None);
        assert_eq!(found, [false; 2], "{name}: by play, by history");
    }
}

/// With fewer games, to save time. Without a fault they are quiet, so it is the
/// fault that is found.
#[test]
#[cfg_attr(debug_assertions, ignore = "it takes minutes in debug")]
fn every_planted_fault_is_found() {
    for (name, plan) in GAMES {
        for (fault, red) in [
            (Fault::None, [false, false]),
            (Fault::LoadedCard, [true, false]),
            (Fault::OneStream, [true, true]),
            // In Leduc, half of the cards check and half bet, as without a fault.
            (Fault::ActionFromCard, [true, name == "Kuhn"]),
        ] {
            let found = accused(name, &plan, plan.routine, FAULTY, fault);
            assert_eq!(found, red, "{name}, {fault:?}: by play, by history");
        }
    }
}
