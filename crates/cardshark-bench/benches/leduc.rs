//! How long does one step of 256 Leduc tables take on one thread, without Python?
//!
//! A step is one decision at each table, with its view, mask and observation, and
//! the deals in between. How to run it: `BUILDING.md`, "How fast is it?".

use std::hint::black_box;

use cardshark_batch::{one_seed, Batch};
use cardshark_core::rng::Origin;
use cardshark_games::small_poker::{leduc, SmallPoker, SmallPokerEncoder};
use criterion::{criterion_group, criterion_main, Criterion, Throughput};

const TABLES: usize = 256;
/// Steps in the list of recorded actions; then the games begin anew.
const RECORDED: usize = 6000;

fn batch() -> Batch<SmallPoker, SmallPokerEncoder> {
    let game = SmallPoker::new(&leduc().default_variant());
    let encoder = SmallPokerEncoder::new(&game);
    let tables = one_seed(1, Origin::Benchmark, 0..256);
    Batch::new(game, encoder, tables, &[]).expect("a valid batch")
}

fn steps(criterion: &mut Criterion) {
    let mut group = criterion.benchmark_group("leduc_256");
    group.throughput(Throughput::Elements(TABLES as u64));
    let mut actions = vec![0; TABLES];

    for (name, finals) in [("random", true), ("random_without_finals", false)] {
        group.bench_function(name, |timer| {
            let mut batch = batch();
            let mut rows = batch.rows();
            rows.finals = rows.finals.filter(|_| finals);
            timer.iter(|| {
                batch.random_actions(&mut actions).expect("a legal choice");
                batch.step(&actions, &mut rows.out()).expect("a step");
                black_box(&rows);
            });
        });
    }

    let mut first = batch();
    let mut rows = first.rows();
    let mut list = Vec::with_capacity(RECORDED * TABLES);
    for _ in 0..RECORDED {
        first.random_actions(&mut actions).expect("a legal choice");
        first.step(&actions, &mut rows.out()).expect("a step");
        list.extend_from_slice(&actions);
    }
    let (list, _) = list.as_chunks::<TABLES>();
    group.bench_function("recorded", |timer| {
        let (mut batch, mut step) = (batch(), 0);
        timer.iter(|| {
            if step == RECORDED {
                (batch, step) = (self::batch(), 0);
            }
            batch.step(&list[step], &mut rows.out()).expect("a step");
            step += 1;
            black_box(&rows);
        });
    });
    group.finish();
}

criterion_group!(benches, steps);
criterion_main!(benches);
