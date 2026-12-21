//! PR-5 and PR-6 (task 10): one CFR+ iteration on Leduc, and an exact best
//! response on Kuhn and Leduc, on one thread without Python. PR-5's time to an
//! exploitability of 1e-3 is N* × one iteration; N* is an exact count, printed
//! first. How to run it: `BUILDING.md`, "How fast is it?".

use std::hint::black_box;

use cardshark_algos::best_response::{best_response, exploitability};
use cardshark_algos::cfr::Solver;
use cardshark_algos::policy::{Algorithm, TabularPolicy};
use cardshark_core::game::Seat;
use cardshark_core::tree::TreeHandle;
use cardshark_games::{find, tree};
use criterion::{criterion_group, criterion_main, Criterion};

fn game(id: &str) -> TreeHandle {
    let variant = find(id).expect("a game").schema().default_variant();
    tree(&variant, 1_000_000).expect("a small tree")
}

/// N*, the first iteration after which CFR+'s average policy on Leduc has an
/// exploitability of at most 1e-3 chips per game, and that policy.
fn n_star(leduc: &TreeHandle) -> (u64, TabularPolicy) {
    let mut solver = Solver::new(leduc, Algorithm::CfrPlus, u64::MAX);
    loop {
        solver.iterate();
        let policy = solver.average_policy();
        if exploitability(leduc, &policy).expect("two seats").value <= 1e-3 {
            return (solver.done(), policy);
        }
    }
}

fn solvers(criterion: &mut Criterion) {
    let (kuhn, leduc) = (game("kuhn"), game("leduc"));
    let (n, solved) = n_star(&leduc);
    println!("N* = {n} CFR+ iterations on Leduc to an exploitability of at most 1e-3");
    let mut solver = Solver::new(&leduc, Algorithm::CfrPlus, u64::MAX);
    criterion.bench_function("cfr_plus_iteration_leduc", |timer| {
        timer.iter(|| solver.iterate());
    });
    let cases = [
        ("kuhn_uniform", &kuhn, TabularPolicy::uniform(&kuhn)),
        ("leduc_uniform", &leduc, TabularPolicy::uniform(&leduc)),
        ("leduc_at_n_star", &leduc, solved),
    ];
    for (name, tree, policy) in &cases {
        for seat in [0, 1] {
            let name = format!("best_response_{name}_seat_{seat}");
            criterion.bench_function(&name, |timer| {
                timer.iter(|| black_box(best_response(tree, policy, Seat::new(seat))));
            });
        }
    }
}

criterion_group!(benches, solvers);
criterion_main!(benches);
