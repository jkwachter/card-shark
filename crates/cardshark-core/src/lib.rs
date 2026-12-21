//! What every card game shares: cards, the options of a game, the game
//! trait, what a seat may see, random numbers, and the whole tree of a game.
//!
//! This crate depends on no other cardshark crate, and never on Python.

pub mod cards;
pub mod game;
pub mod rng;
pub mod tree;
pub mod variant;
pub mod view;
