//! The rules of the games, one module per game, and the decks they are played
//! with. [`find`] gives a game by its id, and [`visit_game`] sets it up.
//!
//! Of the cardshark crates, this one may depend on `cardshark-core`
//! only. It never depends on Python.

pub mod decks;
mod registry;
pub mod small_poker;

pub use registry::{find, registry, tree, visit_game, RegisteredGame, UnknownGame};
