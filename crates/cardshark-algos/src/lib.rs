//! Solvers, exact best response and exploitability (C-11, C-12) on the flat tree
//! of a game. Task 07a of iteration 03 adds the policy that solvers write and best
//! response reads; task 7 adds CFR+ and DCFR, task 6 best response.

pub mod best_response;
pub mod cfr;
pub mod policy;
