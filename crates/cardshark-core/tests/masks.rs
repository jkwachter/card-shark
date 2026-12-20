//! A mask works on 64 actions at once. Here it is compared with a plain list.

use std::panic::{catch_unwind, AssertUnwindSafe};

use cardshark_core::game::{Action, Mask};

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
