//! All tests of this crate that need nothing private.
//!
//! Every test program is optimized as a whole for the release tests, which
//! takes seconds. So a new test file comes here, with its `mod` line.

mod best_response;
#[path = "../common/mod.rs"]
mod common;
mod openspiel;
mod policy;
mod python_face;
mod solvers;
