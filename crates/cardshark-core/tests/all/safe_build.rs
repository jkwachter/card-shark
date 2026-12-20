//! The other tests rely on a build that stops at a wrong number. Nothing else
//! would notice if a profile or a variable switched this off.
//! `ci/check.py` demands that both tests ran, the second one in debug only.

use std::hint::black_box;

#[test]
#[should_panic(expected = "attempt to add with overflow")]
fn a_sum_that_does_not_fit_stops_every_build() {
    black_box(black_box(u8::MAX) + black_box(1));
}

#[test]
#[cfg(debug_assertions)]
#[should_panic(expected = "assertions are on")]
fn debug_assertions_stop_the_debug_build() {
    debug_assert!(black_box(false), "assertions are on");
}
