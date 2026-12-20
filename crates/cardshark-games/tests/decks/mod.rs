//! Every deck passes the same checks, whether cardshark ships it or not.
//!
//! These tests stand outside `cardshark-core` and reach it through public items
//! only, as any later deck will.

mod checks;
mod foreign;
pub mod invented;
mod look_alikes;
mod shipped;
mod versions;
