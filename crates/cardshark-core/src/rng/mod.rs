//! Random numbers: from a seed to the cards that are dealt.
//!
//! Nothing here keeps a stream that games share. Every number has an address,
//! made of the seed, what the game is for, the environment, the game, the
//! shuffle and the draw. So a game can be dealt again on its own, at any time,
//! on any system, and in any order.
//!
//! ```
//! use cardshark_core::rng::{GameCounter, Origin, RootKey};
//!
//! let mut games = GameCounter::new(RootKey::from_seed(7), Origin::Training, 0);
//! let game = games.next_game()?;
//! let mut draws = game.shuffle(0).draws();
//! // Three cards are left, one of each kind: an even choice among them.
//! let first = draws.choose([1, 1, 1]);
//! assert!(first < 3);
//! // The same address always gives the same card.
//! assert_eq!(game.shuffle(0).draws().choose([1, 1, 1]), first);
//! # Ok::<(), cardshark_core::rng::GameNumberTooLarge>(())
//! ```
//!
//! | Who draws | Gets | From |
//! |---|---|---|
//! | The dealer | [`ShuffleDraws`] | [`ShuffleKey::draws`] |
//! | A player | [`DecisionDraws`] | [`ShuffleKey::agent`] |
//! | A sampler of hidden cards | [`DecisionDraws`], one for each world | [`ShuffleKey::sampler`] |
//!
//! A player gets nothing else from this module. From a root key, a game address
//! or a shuffle key, it could compute the cards of the others.
//!
//! The rest of this page is the contract that this module implements.
#![doc = include_str!("CONTRACT.md")]

mod address;
mod cipher;
mod draws;

pub use address::{GameAddress, GameCounter, GameNumberTooLarge, Origin, RootKey};
pub use draws::{DecisionDraws, SamplerKey, ShuffleDraws, ShuffleKey};
