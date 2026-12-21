//! All tests of this crate, in one program.
//!
//! Every test program is optimized as a whole for the release tests, which
//! takes seconds. So a new test file comes here, with its `mod` line.

#[path = "../conformance/mod.rs"]
mod conformance;
mod deals;
#[path = "../decks/mod.rs"]
mod decks;
mod kuhn_three_players;
mod registry;
#[path = "../small_poker/mod.rs"]
mod small_poker;
mod small_poker_variants;
#[path = "../trait_sketches/mod.rs"]
mod trait_sketches;
mod tree;
