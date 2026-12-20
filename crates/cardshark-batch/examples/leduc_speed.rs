//! How fast does the batch play Leduc at random on one thread? For `ci/measure.py`:
//!
//! ```text
//! leduc_speed [recorded] [no-finals]
//! ```
//!
//! A step is one decision of a player, with its view, mask and observation, the
//! random choice, and the deals in between. Nothing else is counted. `recorded`
//! plays the same actions from a list, so the time is that of the engine without
//! the choice. `no-finals` leaves out what each seat sees at the end of a game.

use std::hint::black_box;
use std::time::{Duration, Instant};

use cardshark_batch::{one_seed, Batch, BatchError};
use cardshark_core::rng::Origin;
use cardshark_games::small_poker::{leduc, SmallPoker, SmallPokerEncoder};

const TABLES: usize = 256;
/// Steps of the whole batch between two looks at the clock.
const PIECE: usize = 100;

fn main() -> Result<(), BatchError> {
    let words: Vec<String> = std::env::args().skip(1).collect();
    let wants = |word: &str| words.iter().any(|given| given == word);
    let new = || {
        let game = SmallPoker::new(&leduc().default_variant());
        let encoder = SmallPokerEncoder::new(&game);
        let tables = one_seed(1, Origin::Benchmark, 0..256);
        Batch::new(game, encoder, tables, &[])
    };
    let mut batch = new()?;
    let mut rows = batch.rows();
    if wants("no-finals") {
        rows.finals = None;
    }
    let mut actions = vec![0; TABLES];

    let mut list = Vec::new();
    if wants("recorded") {
        for _ in 0..60 * PIECE {
            batch.random_actions(&mut actions)?;
            batch.step(&actions, &mut rows.out())?;
            list.extend_from_slice(&actions);
        }
        batch = new()?;
    }
    let mut play = |pieces: usize| -> Result<u32, BatchError> {
        for step in 0..pieces * PIECE {
            if list.is_empty() {
                batch.random_actions(&mut actions)?;
            } else {
                let at = step % (60 * PIECE);
                if at == 0 {
                    batch = new()?;
                }
                actions.copy_from_slice(&list[at * TABLES..][..TABLES]);
            }
            batch.step(&actions, &mut rows.out())?;
            black_box(&rows);
        }
        Ok(u32::try_from(pieces * PIECE * TABLES).expect("fits"))
    };
    play(5)?; // warm up
    let (start, mut steps) = (Instant::now(), 0);
    while start.elapsed() < Duration::from_secs(1) {
        steps += play(60)?;
    }
    let seconds = start.elapsed().as_secs_f64();
    println!("steps: {steps}");
    println!("steps/s: {:.0}", f64::from(steps) / seconds);
    Ok(())
}
