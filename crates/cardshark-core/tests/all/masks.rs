//! The small numbers of games: their limits, and masks, which work on 64 actions
//! at once and are compared with a plain list here.

use std::panic::{catch_unwind, AssertUnwindSafe};

use cardshark_core::game::{Action, Mask, Place, Seat};

/// Masks, sets and keys have no room for a number at the limit. In a build
/// without overflow checks, seat 32 would even turn into seat 0.
#[test]
fn the_last_number_exists_and_the_next_one_does_not() {
    type New = fn(usize) -> usize;
    let cases: [(New, usize); 3] = [
        (|i| Seat::new(i).index(), 32),
        (|i| Place::new(i).index(), 255),
        (|i| Action::new(i).index(), 65_535),
    ];
    for (new, limit) in cases {
        assert_eq!(new(limit - 1), limit - 1);
        assert!(catch_unwind(|| new(limit)).is_err(), "{limit}");
    }
}

#[test]
fn a_mask_is_the_same_as_a_plain_list() {
    let mut mask = Mask::new();
    for len in [0, 1, 63, 64, 65, 127, 128, 129, 200] {
        // None, all, only the last one, only those at the edges of a word, some.
        let sets: [fn(usize, usize) -> bool; 5] = [
            |_, _| false,
            |_, _| true,
            |i, len| i + 1 == len,
            |i, _| matches!(i % 64, 0 | 63),
            |i, _| i % 3 == 1,
        ];
        for set in sets {
            let list: Vec<Action> = (0..len).filter(|&i| set(i, len)).map(Action::new).collect();
            mask.reset(len);
            list.iter().for_each(|&action| mask.insert(action));
            assert_eq!(mask.iter().collect::<Vec<_>>(), list);
            assert_eq!((mask.count(), mask.len()), (list.len(), len));
            assert_eq!(mask.is_empty(), list.is_empty());
            let contained = (0..len + 70).filter(|&i| mask.contains(Action::new(i)));
            assert!(contained.eq(list.iter().map(|action| action.index())));
        }
        // There is no room for an action that the game does not have.
        mask.reset(len);
        let beyond = AssertUnwindSafe(|| mask.insert(Action::new(len)));
        assert!(catch_unwind(beyond).is_err(), "{len}");
    }
}
