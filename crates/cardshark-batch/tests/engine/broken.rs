//! What happens when a call cannot be finished.

use std::panic::{catch_unwind, AssertUnwindSafe};

use cardshark_batch::{one_seed, Batch, BatchError, Rows};
use cardshark_core::rng::Origin;

use crate::tiny::{Tiny, Trouble};
use crate::KeyBytes;

fn tiny(trouble: Trouble, seed: u64) -> Result<Batch<Tiny, KeyBytes>, BatchError> {
    let tables = one_seed(seed, Origin::Test, 0..2);
    Batch::new(Tiny::new(trouble), KeyBytes([60]), tables, &[])
}

fn every_call_is_refused(batch: &mut Batch<Tiny, KeyBytes>, rows: &mut Rows) {
    let broken = Err(BatchError::Broken);
    let before = rows.clone();
    assert_eq!(batch.step(&[0, 0], &mut rows.out()), broken);
    assert_eq!(batch.observe(&mut rows.out()), broken);
    assert_eq!(batch.random_actions(&mut [0, 0]), broken);
    assert_eq!(batch.reset(0, None), broken);
    assert!(batch.agent_draws(0).is_err());
    assert_eq!(*rows, before);
}

#[test]
fn a_deal_without_a_decision_is_not_dropped() {
    let (mut at_the_start, mut later) = (0, [0; 2]);
    for seed in 0..30 {
        let mut batch = match tiny(Trouble::JackEndsTheDeal, seed) {
            Ok(batch) => batch,
            Err(error) => {
                assert!(matches!(error, BatchError::NoDecision { .. }), "{error}");
                at_the_start += 1;
                continue;
            }
        };
        let mut rows = batch.rows();
        let next = |_| match seed % 2 {
            0 => batch.step(&[0, 0], &mut rows.out()).err(),
            _ => batch.reset(1, None).err(),
        };
        let error = (0..1_000)
            .find_map(next)
            .expect("a jack within 1,000 deals");
        let BatchError::NoDecision { table, number } = error else {
            panic!("{error}");
        };
        assert_eq!(batch.number(table), number);
        let text = format!(
            "table {table}: game {} of environment {table} was over before any seat had to \
             decide. A batch cannot report such a deal yet",
            number.game
        );
        assert_eq!(error.to_string(), text);
        every_call_is_refused(&mut batch, &mut rows);
        later[usize::from(seed % 2 == 1)] += 1;
    }
    assert!(at_the_start > 0 && !later.contains(&0));
}

#[test]
fn a_panic_in_the_middle_of_a_step_breaks_the_batch() {
    let mut batch = tiny(Trouble::JackRefusesWhatTheMaskAllows, 1).unwrap();
    let mut rows = batch.rows();
    let until_it_panics = || {
        (0..1_000).for_each(|_| batch.step(&[0, 0], &mut rows.out()).unwrap());
    };
    assert!(catch_unwind(AssertUnwindSafe(until_it_panics)).is_err());
    every_call_is_refused(&mut batch, &mut rows);
}

#[test]
fn a_game_with_one_seat_and_one_action_can_be_played() {
    let mut batch = tiny(Trouble::None, 1).unwrap();
    let (mut rows, mut actions) = (batch.rows(), [9; 2]);
    batch.random_actions(&mut actions).unwrap();
    assert_eq!(actions, [0; 2]);
    batch.step(&actions, &mut rows.out()).unwrap();
    assert_eq!((rows.done, rows.returns), (vec![true; 2], vec![1; 2]));
}
