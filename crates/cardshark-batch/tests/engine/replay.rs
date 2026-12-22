//! A batch that is rebuilt from game numbers and actions goes on as the old one
//! would have.

use cardshark_batch::{one_seed, Batch, BatchError};
use cardshark_core::game::Game;
use cardshark_core::rng::{GameCounter, Origin, RootKey};
use cardshark_games::small_poker::{kuhn, SmallPoker};

use crate::hearts::Hearts;
use crate::{leduc_batch, leduc_game, random_step, tables, KeyBytes, SEED};

const TABLES: usize = 4;

/// Stops after each of these numbers of steps, rebuilds the tables and plays on
/// with both, into the games after the unfinished ones. Returns the most actions
/// that one unfinished game had.
fn go_on<G: Game>(
    game: impl Fn() -> G,
    (carried, size): (&[i64], usize),
    stops: impl IntoIterator<Item = usize>,
    steps: usize,
) -> usize {
    let start = |games: [u64; TABLES]| {
        let counter =
            |(env, &game)| GameCounter::resume(RootKey::from_seed(SEED), Origin::Test, env, game);
        let counters = (0..).zip(&games).map(counter).collect();
        Batch::new(game(), KeyBytes([size]), counters, carried).unwrap()
    };
    let mut longest = 0;
    for stop in stops {
        let mut batch = start([0; TABLES]);
        let mut rows = batch.rows();
        (0..stop).for_each(|_| random_step(&mut batch, &mut rows));
        let games: [u64; TABLES] = std::array::from_fn(|at| batch.number(at).game);
        let mut twin = start(games);
        for at in 0..TABLES {
            let actions = batch.unfinished(at).unwrap();
            twin.replay(at, &actions).unwrap();
            assert_eq!(twin.unfinished(at).unwrap(), actions);
            longest = longest.max(actions.len());
        }
        let mut twin_rows = twin.rows();
        batch.observe(&mut rows.out()).unwrap();
        twin.observe(&mut twin_rows.out()).unwrap();
        for step in 0..=steps {
            // Rows without a result keep old finals, which the twin never had.
            for rows in [&mut rows, &mut twin_rows] {
                let finals = rows
                    .finals
                    .as_mut()
                    .unwrap()
                    .chunks_mut(size * game().seats());
                let running = finals.zip(&rows.done).filter(|(_, &done)| !done);
                running.for_each(|(finals, _)| finals.fill(0.0));
            }
            assert!(rows == twin_rows, "{step} steps after a stop at {stop}");
            for at in 0..TABLES {
                assert_eq!(batch.number(at), twin.number(at));
                assert_eq!(batch.info_state_key(at), twin.info_state_key(at));
            }
            random_step(&mut batch, &mut rows);
            random_step(&mut twin, &mut twin_rows);
        }
        let ended = |at| batch.number(at).game > games[at] + 1;
        assert!((0..TABLES).all(ended), "too few steps after {stop}");
    }
    longest
}

#[test]
fn small_poker_goes_on_from_any_step() {
    let stops = || (0..12).chain([97]);
    assert!(go_on(leduc_game, (&[], 200), stops(), 60) >= 5);
    let kuhn_game = || SmallPoker::new(&kuhn().default_variant());
    assert_eq!(go_on(kuhn_game, (&[], 200), stops(), 60), 2);
}

/// The first hand of Hearts, 12 actions to pass and 52 to play.
const HEARTS: (&[i64], usize) = (&[1, 0, 0, 0, 0], 1_200);

/// All four seats pass at the same time, and the batch asks them one after the
/// other. It stops within the three cards of one seat, between two seats, and
/// before the last card of the hand.
#[test]
fn hearts_goes_on_in_the_middle_of_a_pass() {
    assert_eq!(go_on(Hearts::new, HEARTS, [1, 6, 63], 130), 63);
}

#[test]
#[ignore = "every action of a hand takes seconds; the check stops at three of them"]
fn hearts_goes_on_from_every_action() {
    assert_eq!(go_on(Hearts::new, HEARTS, 0..=64, 130), 63);
}

/// Nobody can call first, the actions 5 and -1 do not exist, and four checks end
/// a game of Leduc.
#[test]
fn a_list_that_does_not_fit_is_refused() {
    for (actions, turn) in [
        (&[2][..], 0),
        (&[1, 5], 1),
        (&[1, -1], 1),
        (&[1, 1, 1, 1], 3),
    ] {
        let mut batch = leduc_batch(tables(2));
        let number = batch.number(1);
        let error = batch.replay(1, actions).unwrap_err();
        let table = 1;
        let expected = BatchError::Replay {
            table,
            number,
            turn,
        };
        assert_eq!(error, expected);
        let text = format!("table 1: action {turn} of game 0 is not legal there, or ends the game");
        assert_eq!(error.to_string(), text);
        assert_eq!(batch.unfinished(0), Err(BatchError::Broken));
        assert_eq!(batch.replay(0, &[]), Err(BatchError::Broken));
    }
}

#[test]
fn the_actions_of_a_lobby_game_are_not_given_out() {
    let batch = leduc_batch(one_seed(SEED, Origin::Lobby, 0..1));
    assert_eq!(batch.unfinished(0), Err(BatchError::Lobby));
}
