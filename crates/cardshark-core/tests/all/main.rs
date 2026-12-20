//! All tests of this crate that need no program of their own.
//!
//! Every test program is optimized as a whole for the release tests, which
//! takes seconds. So a new test file comes here, with its `mod` line. Only a
//! test that replaces the allocator needs a program for itself.

mod cards;
mod checks;
mod masks;
mod no_fixed_deck;
mod rng_contract;
mod safe_build;
mod variants;
