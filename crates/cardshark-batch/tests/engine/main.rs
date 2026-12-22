//! The batch plays the games that the plain `play` plays, and refuses or stops
//! where it should.

mod binding;
mod broken;
#[path = "../../../cardshark-games/tests/trait_sketches/hearts.rs"]
mod hearts;
mod replay;
mod same_games;
mod tiny;

use std::panic::{catch_unwind, AssertUnwindSafe};

use cardshark_batch::{one_seed, Batch, BatchError, LegalAction, Refusal, Rows};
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

fn play_on_alike<G: Game, E: Encoder<G>>(batch: &mut Batch<G, E>, twin: &mut Batch<G, E>) {
    let (mut rows, mut twin_rows) = (batch.rows(), twin.rows());
    for _ in 0..50 {
        random_step(batch, &mut rows);
        random_step(twin, &mut twin_rows);
        assert_eq!(rows, twin_rows);
    }
}

fn legal((number, name): (i64, &str)) -> LegalAction {
    let name = name.to_owned();
    LegalAction { number, name }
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
    for (action, name, text) in [
        (2, Some("call"), "\"call\""),
        (5, None, "number 5"),
        (-1, None, "number -1"),
        ((1 << 16) + 1, None, "number 65537"),
        ((1 << 32) + 1, None, "number 4294967297"),
        (i64::MIN, None, "number -9223372036854775808"),
    ] {
        let mut wrong = actions.clone();
        (wrong[3], wrong[4]) = (action, action);
        // The masks of the caller are no permission.
        rows.masks.fill(true);
        let error = batch.step(&wrong, &mut rows.out()).unwrap_err();
        assert!(rows.masks.iter().all(|&legal| legal));
        rows.masks.clone_from(&before.masks);
        assert_eq!(rows, before);
        let text = format!("table 3: seat 0 may not choose {text} now; legal: check, bet");
        assert_eq!(error.to_string(), text);
        let expected = Refusal {
            table: 3,
            seat: Seat::new(0),
            action,
            name: name.map(str::to_owned),
            legal: [(1, "check"), (3, "bet")].map(legal).to_vec(),
        };
        assert_eq!(error, BatchError::Refused(expected));
    }
    // Every table is checked, the last one too.
    for table in 0..5 {
        let mut wrong = actions.clone();
        wrong[table] = 2;
        let error = batch.step(&wrong, &mut rows.out()).unwrap_err();
        assert!(matches!(error, BatchError::Refused(refusal) if refusal.table == table));
        assert_eq!(rows, before);
    }
    play_on_alike(&mut batch, &mut twin);
}

/// The caller owns the buffers. One that is too long may be laid out in another
/// way, so the batch refuses it as well.
#[test]
fn a_buffer_of_the_wrong_size_is_refused_before_a_table_moves() {
    fn resize<T: Default>(column: &mut Vec<T>, longer: bool) {
        if longer {
            column.push(T::default());
        } else {
            column.pop();
        }
    }
    let (mut batch, mut twin) = (leduc_batch(tables(2)), leduc_batch(tables(2)));
    let mut actions = [0; 2];
    batch.random_actions(&mut actions).unwrap();
    for name in [
        "observations",
        "masks",
        "seats",
        "done",
        "returns",
        "finals",
    ] {
        for (longer, step) in [(false, false), (false, true), (true, false), (true, true)] {
            let mut rows = batch.rows();
            match name {
                "observations" => resize(&mut rows.observations, longer),
                "masks" => resize(&mut rows.masks, longer),
                "seats" => resize(&mut rows.seats, longer),
                "done" => resize(&mut rows.done, longer),
                "returns" => resize(&mut rows.returns, longer),
                _ => resize(rows.finals.as_mut().unwrap(), longer),
            }
            let call = || match step {
                true => batch.step(&actions, &mut rows.out()),
                false => batch.observe(&mut rows.out()),
            };
            let panic = catch_unwind(AssertUnwindSafe(call)).expect_err(name);
            let text = panic.downcast_ref::<String>().unwrap();
            assert!(text.contains(&format!("buffer {name:?}")), "{text}");
        }
    }
    play_on_alike(&mut batch, &mut twin);
}

/// With a list that is too short, the last tables would stand still and show old
/// rows. New rows hold nothing yet.
#[test]
fn every_table_needs_exactly_one_action() {
    let (mut batch, mut twin) = (leduc_batch(tables(2)), leduc_batch(tables(2)));
    let mut rows = batch.rows();
    let finals = rows.finals.iter().flatten();
    assert!(rows.observations.iter().chain(finals).all(|&x| x == 0.0));
    assert!(!rows.masks.contains(&true));
    assert_eq!(
        (&rows.seats[..], &rows.returns[..]),
        (&[0; 2][..], &[0; 4][..])
    );
    for len in [0, 1, 3] {
        let mut actions = vec![1; len]; // to check is legal at first
        let step = AssertUnwindSafe(|| batch.step(&actions, &mut rows.out()));
        assert!(catch_unwind(step).is_err(), "{len}");
        let choose = AssertUnwindSafe(|| batch.random_actions(&mut actions));
        assert!(catch_unwind(choose).is_err(), "{len}");
    }
    play_on_alike(&mut batch, &mut twin);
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
