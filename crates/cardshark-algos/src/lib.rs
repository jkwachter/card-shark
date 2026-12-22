//! Solvers, exact best response and exploitability (C-11, C-12) on the flat tree
//! of a game. Task 07a of iteration 03 adds the policy that solvers write and best
//! response reads; tasks 7 and 7c add CFR+, DCFR and PCFR+, task 6 best response,
//! task 3 of iteration 04 external-sampling MCCFR.

pub mod best_response;
pub mod cfr;
pub mod mccfr;
pub mod policy;
