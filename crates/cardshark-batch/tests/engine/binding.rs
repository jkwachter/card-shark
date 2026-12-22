//! What Python gets, compared with what the engine writes, and where its memory
//! is. The files under test belong to the binding. They are included here because
//! `cargo test` cannot load the binding itself, and because no game with several
//! units per point exists yet.

#[path = "../../../cardshark-py/src/columns.rs"]
#[expect(dead_code, reason = "some of it is only for Python")]
mod columns;
#[path = "../../../cardshark-py/src/pool.rs"]
#[expect(dead_code, reason = "some of it is only for Python")]
mod pool;

use cardshark_batch::{Batch, Rows};
use cardshark_core::game::{Game, GameVisitor};
use cardshark_core::rng::{GameCounter, Origin, RootKey};
use cardshark_core::view::Encoder;
use cardshark_games::{find, visit_game};
use columns::{Memory, SetUp};

const TABLES: usize = 8;
const STEPS: usize = 200;
const SEED: u64 = 7;

/// Plays the same games through the binding and through the engine. Returns the
/// checksum of every byte of every column.
struct Compare {
    origin: Origin,
    units_per_point: u32,
    binding: Box<dyn columns::AnyTables>,
}

impl GameVisitor for Compare {
    type Out = u32;

    fn visit<G: Game, E: Encoder<G> + 'static>(mut self, game: G, encoder: E) -> u32 {
        let root = RootKey::from_seed(SEED);
        let counter = |env| GameCounter::resume(root, self.origin, env, 5);
        let mut batch = Batch::new(game, encoder, (3..11).map(counter).collect(), &[]).unwrap();
        let (mut rows, mut actions, mut crc, mut ended) = (batch.rows(), vec![0; TABLES], !0, 0);
        let number = |batch: &Batch<G, E>, at| i64::try_from(batch.number(at).game).unwrap();
        let mut before = [5; TABLES];
        // The same memory for all steps, so it still holds the one before.
        let columns = self.binding.facts().columns.iter();
        let memory = columns.map(|column| Memory::new(TABLES * column.row_bytes()).unwrap());
        let mut memory: Vec<_> = memory.collect();
        for step in 0..STEPS {
            rows.finals.as_mut().unwrap().fill(0.0);
            let mut found: Vec<_> = memory.iter_mut().collect();
            let done = match step {
                0 => {
                    batch.observe(&mut rows.out()).unwrap();
                    self.binding.observe(&mut found)
                }
                100 => {
                    (0..TABLES).for_each(|at| batch.reset(at, None).unwrap());
                    batch.observe(&mut rows.out()).unwrap();
                    self.binding.deal_again(&mut found)
                }
                _ => {
                    batch.random_actions(&mut actions).unwrap();
                    let mut same = vec![0; TABLES];
                    self.binding.random_actions(&mut same).unwrap();
                    assert_eq!(actions, same);
                    batch.step(&actions, &mut rows.out()).unwrap();
                    self.binding.step(&actions, &mut found)
                }
            };
            done.unwrap();
            let now = std::array::from_fn(|at| number(&batch, at));
            let expected = self.expected(&rows, before, now);
            let names = self
                .binding
                .facts()
                .columns
                .iter()
                .map(|column| column.name);
            for ((found, expected), name) in memory.iter_mut().zip(expected).zip(names) {
                let found = bytes(found);
                assert!(found == expected, "{name} in step {step}");
                crc = checksum(crc, &found);
            }
            let keys = self.binding.info_state_key().ok().unwrap();
            let legal = self.binding.legal_actions().ok().unwrap();
            for at in 0..TABLES {
                assert_eq!(keys[at], batch.info_state_key(at).unwrap());
                assert_eq!(legal[at], batch.legal_actions(at).unwrap());
            }
            ended += rows.done.iter().filter(|&&done| done).count();
            before = now;
        }
        assert!(ended > 100, "only {ended} games ended");
        !crc
    }
}

impl Compare {
    fn expected(&self, rows: &Rows, before: [i64; TABLES], now: [i64; TABLES]) -> [Vec<u8>; 11] {
        let floats = |list: &[f32]| list.iter().flat_map(|n| n.to_le_bytes()).collect();
        let whole = |list: &[i64]| list.iter().flat_map(|n| n.to_le_bytes()).collect();
        let truths = |list: &[bool]| list.iter().map(|&truth| u8::from(truth)).collect();
        let units = rows.returns.iter().map(|&n| i16::try_from(n).unwrap());
        let one_point = f32::from(u8::try_from(self.units_per_point).unwrap());
        let rewards: Vec<_> = units.map(|n| f32::from(n) / one_point).collect();
        let ended = rows.done.iter().zip(before);
        let ended: Vec<_> = ended
            .map(|(&done, game)| if done { game } else { -1 })
            .collect();
        [
            floats(&rows.observations),
            truths(&rows.masks),
            whole(&rows.seats),
            floats(&rewards),
            whole(&rows.returns),
            truths(&rows.done),
            vec![0; TABLES],
            floats(rows.finals.as_ref().unwrap()),
            whole(&ended),
            whole(&[0, 1, 2, 3, 4, 5, 6, 7]),
            whole(&now),
        ]
    }
}

/// With eight rows, every column is a number of whole words.
fn bytes(memory: &mut Memory) -> Vec<u8> {
    let words = memory.whole().iter();
    let all: Vec<_> = words.flat_map(|n| n.to_le_bytes()).collect();
    assert_eq!(all.len(), memory.bytes());
    all
}

/// CRC-32, as `zlib.crc32` in Python.
fn checksum(crc: u32, bytes: &[u8]) -> u32 {
    bytes.iter().fold(crc, |crc, &byte| {
        (0..8).fold(crc ^ u32::from(byte), |crc, _| {
            crc >> 1 ^ if crc & 1 == 1 { 0xedb8_8320 } else { 0 }
        })
    })
}

/// The tests in Python expect the same three numbers for one unit per point.
#[test]
fn python_gets_what_the_engine_writes() {
    let (training, evaluation) = (Origin::Training, Origin::Evaluation);
    for (id, origin, units_per_point, expected) in [
        ("kuhn", training, 1, 0xa2e2_b7b4),
        ("leduc", training, 1, 0xbdf6_e0b9),
        ("leduc", evaluation, 1, 0xea8c_9c21),
        ("kuhn", training, 4, 0xeda4_a1d2),
    ] {
        let variant = find(id).unwrap().schema().default_variant();
        let set_up = SetUp {
            tables: 8,
            seeds: vec![SEED],
            origin,
            first_env: 3,
            first_game: 5,
            unfinished: None,
            units_per_point,
        };
        let binding = visit_game(&variant, set_up).ok().unwrap();
        let compare = Compare {
            origin,
            units_per_point,
            binding,
        };
        let found = visit_game(&variant, compare);
        assert_eq!(
            found, expected,
            "{id} for {origin:?} with {units_per_point} units per point: {found:#x}"
        );
    }
}

/// Memory that is let go is counted as free at once, and no more than four steps
/// of it stay. With a limit, held and free memory never pass it together, also
/// when somebody keeps one column and then another. Addresses cannot show this,
/// because the system may give back the same one.
#[test]
fn memory_is_counted_where_it_is() {
    const SIZES: [usize; 2] = [1000, 10];
    const LIMIT: usize = 8000;
    let pool = pool::Pool::new(SIZES.to_vec(), Some(LIMIT));
    let take = || pool.take().ok().expect("below the limit");
    let first = take();
    assert_eq!(pool.counts(), (vec![0, 0], vec![1, 1]));
    let second = take();
    drop(first);
    assert_eq!(pool.counts(), (vec![1, 1], vec![1, 1]));
    let third = take();
    assert_eq!(pool.counts(), (vec![0, 0], vec![2, 2]));
    drop((second, third));
    assert_eq!(pool.counts(), (vec![2, 2], vec![0, 0]));
    let many: Vec<_> = (0..7).map(|_| take()).collect();
    drop(many);
    assert_eq!(pool.counts(), (vec![4, 4], vec![0, 0]));
    let within = || {
        let (free, held) = pool.counts();
        let pieces = free.iter().zip(held).map(|(free, held)| free + held);
        let bytes: usize = pieces.zip(SIZES).map(|(count, size)| count * size).sum();
        assert!(bytes <= LIMIT, "{bytes} bytes");
    };
    // A step needs one piece of every column, so the kept ones may fill only the rest.
    for (column, other, kept) in [(0, 1, 7), (1, 0, 700)] {
        let mut held = Vec::new();
        while let Ok(mut step) = pool.take() {
            held.push(step.swap_remove(column));
            drop(step);
            within();
        }
        assert_eq!(held.len(), kept);
        assert_eq!(kept, (LIMIT - SIZES[other]) / SIZES[column]);
    }
}
