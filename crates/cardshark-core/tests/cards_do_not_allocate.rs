//! Games look cards up in the middle of play, where memory must not be
//! allocated. This file holds a single test because it replaces the allocator.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::hint::black_box;

use cardshark_core::cards::{Deck, Label};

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

#[test]
fn looking_cards_up_allocates_nothing() {
    let deck = Deck::builder("test", 1)
        .attribute("colour", [Label::new("red", "R", "r")])
        .card(Label::new("red", "R", "r"), 3, &[("colour", "red")])
        .card(Label::new("star", "*", "x"), 1, &[])
        .build()
        .unwrap();
    let before = ALLOCATIONS.get();
    assert!(before > 0, "the counter does not count");
    for card in deck.cards() {
        black_box(deck.card_type(card.index()));
        black_box(deck.copies(card));
        for attribute in deck.attributes() {
            black_box(deck.value(card, attribute));
            black_box(deck.values(attribute).count());
        }
    }
    assert_eq!(ALLOCATIONS.get(), before);
}
