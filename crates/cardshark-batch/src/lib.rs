//! Steps many games of one kind at once.
//!
//! Every table plays its own deal and always waits for exactly one seat. A
//! [`step`](Batch::step) takes one action for each table and fills one row for
//! each table, in buffers that the caller owns:
//!
//! ```
//! # use cardshark_batch::{one_seed, Batch, BatchError};
//! # use cardshark_core::{game::Game, rng::Origin, view::Encoder};
//! # fn train<G: Game, E: Encoder<G>>(game: G, encoder: E) -> Result<(), BatchError> {
//! let tables = one_seed(7, Origin::Training, 0..256);
//! let mut batch = Batch::new(game, encoder, tables, &[])?;
//! let (mut rows, mut actions) = (batch.rows(), vec![0; 256]);
//! batch.observe(&mut rows.out())?;
//! for _ in 0..1_000 {
//!     batch.random_actions(&mut actions)?; // or a policy that reads the rows
//!     batch.step(&actions, &mut rows.out())?;
//! }
//! # Ok(())
//! # }
//! ```
//!
//! Which cards a table gets follows from the random-number contract alone: from
//! seed, origin, environment number and game number. So a table plays the same
//! games alone as among others, and the same games as
//! [`play`](cardshark_core::game::play).
//!
//! Of the cardshark crates, this one may depend on `cardshark-core`
//! only. It never depends on Python. It works with any game and names none.

mod batch;
mod error;
mod rows;
mod table;

pub use batch::{one_seed, Batch};
pub use error::{BatchError, Refusal};
pub use rows::{Out, Rows};
pub use table::LegalAction;
