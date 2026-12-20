//! A step in training may not ask for memory, also when a game ends and the
//! next one is dealt. This file holds a single test because it replaces the
//! allocator.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

use cardshark_batch::{one_seed, Batch};
use cardshark_core::game::Game;
use cardshark_core::rng::Origin;
use cardshark_core::view::{Encoder, Knowledge};
use cardshark_games::small_poker::{leduc, SmallPoker};

thread_local!(static ALLOCATIONS: Cell<usize> = const { Cell::new(0) });

struct Counting;

// SAFETY: every call goes to the system allocator unchanged. `realloc` and
// `alloc_zeroed` use the default versions, which call `alloc`.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        ALLOCATIONS.with(|count| count.set(count.get() + 1));
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        unsafe { System.dealloc(pointer, layout) }
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

struct Events;

impl<G: Game> Encoder<G> for Events {
    fn version(&self) -> u32 {
        1
    }
    fn shape(&self) -> &[usize] {
        &[1]
    }
    fn encode(&self, _: &G, known: &Knowledge, out: &mut [f32]) {
        out[0] = f32::from(u8::try_from(known.events().len()).unwrap());
    }
}

#[test]
fn steps_allocate_nothing() {
    let game = SmallPoker::new(&leduc().default_variant());
    let tables = one_seed(3, Origin::Test, 0..16);
    let mut batch = Batch::new(game, Events, tables, &[]).unwrap();
    let (mut rows, mut actions) = (batch.rows(), vec![0; 16]);
    let mut games = 0;
    let mut steps = |count: usize| {
        let before = ALLOCATIONS.get();
        for _ in 0..count {
            batch.random_actions(&mut actions).unwrap();
            batch.step(&actions, &mut rows.out()).unwrap();
            games += rows.done.iter().filter(|&&done| done).count();
        }
        ALLOCATIONS.get() - before
    };
    steps(200); // the lists of the view reach their full length
    assert_eq!(steps(1_000), 0);
    assert!(games > 1_000);
    assert!(ALLOCATIONS.get() > 0, "the counter does not count");
}
