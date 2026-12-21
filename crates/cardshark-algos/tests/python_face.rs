//! The figures that python/tests/test_solver.py pins too, bit for bit, on the
//! tree that the registry builds for Python.

use cardshark_algos::best_response::exploitability;
use cardshark_algos::cfr::solve;
use cardshark_algos::policy::{Algorithm, TabularPolicy};
use cardshark_core::tree::TreeError;
use cardshark_games::{find, tree};

const UNIFORM: u64 = 0x4002_fd27_d27d_27d2;
const CFR_PLUS_50: u64 = 0x3fa1_785e_1778_d1f0;

#[test]
fn leducs_exploitability_has_the_bits_that_python_pins() {
    let leduc = tree(&find("leduc").unwrap().schema().default_variant(), 100_000).unwrap();
    let uniform = exploitability(&leduc, &TabularPolicy::uniform(&leduc)).unwrap();
    let solved = solve(&leduc, Algorithm::CfrPlus, 50);
    let solved = exploitability(&leduc, &solved).unwrap();
    let bits = [uniform.value.to_bits(), solved.value.to_bits()];
    assert_eq!(bits, [UNIFORM, CFR_PLUS_50]);
}

#[test]
fn the_registry_refuses_a_tree_above_the_limit() {
    let kuhn = find("kuhn").unwrap().schema().default_variant();
    let too_large = TreeError::TooLarge { max_nodes: 10 };
    assert_eq!(tree(&kuhn, 10).unwrap_err(), too_large);
    assert!(tree(&kuhn, 100).is_ok());
}
