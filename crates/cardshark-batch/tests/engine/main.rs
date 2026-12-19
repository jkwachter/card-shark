//! The batch plays the games that the plain `play` plays, and refuses or stops
//! where it should.

mod broken;
#[path = "../../../cardshark-games/tests/trait_sketches/hearts.rs"]
mod hearts;
mod same_games;
mod tiny;

use cardshark_batch::{one_seed, Batch, BatchError, Refusal, Rows};
use cardshark_core::game::{Game, GameNumber, Seat};
use cardshark_core::rng::{GameCounter, Origin};
use cardshark_core::view::{Encoder, Knowledge};
use cardshark_games::small_poker::{leduc, SmallPoker};

/// The whole key of what the seat knows, so that nothing can be mixed up unseen.
struct KeyBytes([usize; 1]);

impl<G: Game> Encoder<G> for KeyBytes {
    fn version(&self) -> u32 {
        1
    }
    fn shape(&self) -> &[usize] {
        &self.0
    }
    fn encode(&self, _: &G, known: &Knowledge, out: &mut [f32]) {
        let key = known.key();
        assert!(key.len() <= out.len(), "{} numbers", key.len());
        out.fill(-1.0);
        for (out, byte) in out.iter_mut().zip(key) {
            *out = f32::from(byte);
        }
    }
}

const SEED: u64 = 11;
/// How many numbers an observation of Leduc has here.
const SIZE: usize = 200;

fn leduc_game() -> SmallPoker {
    SmallPoker::new(&leduc().default_variant())
}

fn tables(count: u32) -> Vec<GameCounter> {
    one_seed(SEED, Origin::Test, 0..count)
}

fn leduc_batch(counters: Vec<GameCounter>) -> Batch<SmallPoker, KeyBytes> {
    Batch::new(leduc_game(), KeyBytes([SIZE]), counters, &[]).unwrap()
}

/// The sketch of Hearts uses this.
fn bits(set: u64) -> impl Iterator<Item = usize> + Clone {
    (0..64).filter(move |i| set >> i & 1 == 1)
}

fn random_step<G: Game, E: Encoder<G>>(batch: &mut Batch<G, E>, rows: &mut Rows) {
    let mut actions = vec![0; rows.seats.len()];
    batch.random_actions(&mut actions).unwrap();
    batch.step(&actions, &mut rows.out()).unwrap();
}

#[test]
fn a_refused_action_changes_nothing() {
    let (mut batch, mut twin) = (leduc_batch(tables(5)), leduc_batch(tables(5)));
    let mut rows = batch.rows();
    batch.observe(&mut rows.out()).unwrap();
    let mut actions = vec![0; 5];
    batch.random_actions(&mut actions).unwrap();
    let before = rows.clone();
    // Nobody may call before somebody has bet. The numbers 2^16 + 1 and 2^32 + 1
    // would become legal ones if they were cut short.
    for (action, name) in [
        (2, "\"call\""),
        (5, "number 5"),
        (-1, "number -1"),
        ((1 << 16) + 1, "number 65537"),
        ((1 << 32) + 1, "number 4294967297"),
        (i64::MIN, "number -9223372036854775808"),
    ] {
        let mut wrong = actions.clone();
        (wrong[3], wrong[4]) = (action, action);
        // The masks of the caller are no permission.
        rows.masks.fill(true);
        let error = batch.step(&wrong, &mut rows.out()).unwrap_err();
        assert!(rows.masks.iter().all(|&legal| legal));
        rows.masks.clone_from(&before.masks);
        assert_eq!(rows, before);
        let text = format!("table 3: seat 0 may not choose {name} now; legal: check, bet");
        assert_eq!(error.to_string(), text);
        let expected = Refusal {
            table: 3,
            seat: Seat::new(0),
            action,
            name: name.to_owned(),
            legal: vec!["check".to_owned(), "bet".to_owned()],
        };
        assert_eq!(error, BatchError::Refused(expected));
    }
    let mut twin_rows = twin.rows();
    for _ in 0..50 {
        random_step(&mut batch, &mut rows);
        random_step(&mut twin, &mut twin_rows);
        assert_eq!(rows, twin_rows);
    }
}

#[test]
fn looking_again_shows_the_same_rows_without_results() {
    let mut batch = leduc_batch(tables(8));
    let mut rows = batch.rows();
    while !rows.done.contains(&true) {
        random_step(&mut batch, &mut rows);
    }
    let mut again = rows.clone();
    again.observations.fill(7.0);
    again.masks.fill(true);
    again.seats.fill(9);
    batch.observe(&mut again.out()).unwrap();
    assert_eq!(again.done, [false; 8]);
    assert_eq!(again.returns, [0; 16]);
    again.done.clone_from(&rows.done);
    again.returns.clone_from(&rows.returns);
    assert_eq!(again, rows);
}

/// Random-number contract, section 7.
#[test]
fn a_reset_table_goes_on_with_the_next_game() {
    let mut batch = leduc_batch(tables(3));
    let mut rows = batch.rows();
    random_step(&mut batch, &mut rows);
    let before = rows.clone();
    let number = |env, game| GameNumber {
        env,
        game,
        shuffle: 0,
    };
    assert_eq!(batch.number(1), number(1, 0));

    batch.reset(1, None).unwrap();
    assert_eq!(batch.number(1), number(1, 1));
    batch.observe(&mut rows.out()).unwrap();
    let mut counter = tables(2).remove(1);
    counter.next_game().unwrap();
    let mut fresh = leduc_batch(vec![counter]);
    let mut fresh_row = fresh.rows();
    fresh.observe(&mut fresh_row.out()).unwrap();
    let part = |table: usize| table * SIZE..(table + 1) * SIZE;
    assert_eq!(rows.observations[part(1)], fresh_row.observations);
    for other in [0, 2] {
        assert_eq!(
            rows.observations[part(other)],
            before.observations[part(other)]
        );
    }

    // Another counter brings its own games.
    let another = one_seed(12, Origin::Test, 0..1).remove(0);
    batch.reset(1, Some(another)).unwrap();
    assert_eq!(batch.number(1), number(0, 0));
}

#[test]
#[should_panic(expected = "size of the buffer \"returns\"")]
fn a_buffer_of_the_wrong_size_is_refused() {
    let mut batch = leduc_batch(tables(2));
    let mut rows = batch.rows();
    rows.returns.pop();
    batch.step(&[1, 1], &mut rows.out()).unwrap();
}
