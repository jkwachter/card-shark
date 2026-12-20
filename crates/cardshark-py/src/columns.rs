//! Everything that a step shows, for a game that is known only while the program
//! runs. Nothing here knows Python, so that the tests of the engine can include
//! this file and play it with games that no user gets.

use std::cell::UnsafeCell;
use std::mem::size_of;
use std::sync::Arc;

use cardshark_batch::{Batch, BatchError, Out};
use cardshark_core::game::{Action, Actor, Game, GameVisitor, Seat};
use cardshark_core::rng::{GameCounter, Origin, RootKey};
use cardshark_core::view::Encoder;

use super::pool::{Held, Lent, Pool};

/// The memory of one column. `u64` keeps every type in it aligned.
pub struct Memory {
    cells: Box<[UnsafeCell<u64>]>,
    bytes: usize,
}

// SAFETY: Rust reads and writes only through `&mut self`. Once Python holds the
// memory, Rust never looks at it again; what Python's threads do to an array at
// the same time is up to them, as with every NumPy array.
unsafe impl Sync for Memory {}

impl Memory {
    /// Filled with zeros.
    pub fn new(bytes: usize) -> Memory {
        let cells = vec![0_u64; bytes.div_ceil(size_of::<u64>())];
        Memory {
            cells: cells.into_iter().map(UnsafeCell::new).collect(),
            bytes,
        }
    }

    pub fn bytes(&self) -> usize {
        self.bytes
    }

    pub fn pointer(&self) -> *mut u8 {
        UnsafeCell::raw_get(self.cells.as_ptr()).cast()
    }

    /// # Safety
    /// Every pattern of bits in this memory must be a `T`, and `u64` must be
    /// aligned for it.
    unsafe fn all<T>(&mut self) -> &mut [T] {
        let count = self.bytes / size_of::<T>();
        // SAFETY: the memory is ours alone as long as `self` is borrowed, and the
        // caller answers for the type.
        unsafe { std::slice::from_raw_parts_mut(self.pointer().cast(), count) }
    }

    pub fn floats(&mut self) -> &mut [f32] {
        // SAFETY: every pattern is a number.
        unsafe { self.all() }
    }

    pub fn whole(&mut self) -> &mut [i64] {
        // SAFETY: every pattern is a number.
        unsafe { self.all() }
    }

    /// Sets all to false first. Python can leave a byte in an array that is
    /// neither 0 nor 1, and Rust must never see that as a `bool`.
    pub fn truths(&mut self) -> &mut [bool] {
        // SAFETY: every pattern is a byte, and 0 is false.
        unsafe {
            self.all::<u8>().fill(0);
            self.all()
        }
    }
}

/// A type of numbers: its name in NumPy, and how many bytes one takes.
type Kind = (&'static str, usize);
const FLOAT: Kind = ("float32", 4);
const WHOLE: Kind = ("int64", 8);
const TRUTH: Kind = ("bool", 1);

pub struct Column {
    pub name: &'static str,
    pub kind: Kind,
    /// For one row.
    pub shape: Vec<usize>,
}

impl Column {
    fn row_bytes(&self) -> usize {
        self.shape.iter().product::<usize>() * self.kind.1
    }
}

/// What is true of a game for as long as it is played.
pub struct Facts {
    pub columns: Vec<Column>,
    pub actions: Vec<String>,
}

/// Why no table has moved, unless the batch is broken.
#[derive(Debug)]
pub enum StepError {
    /// So much is still held that there is no memory for another step.
    Full(Held),
    Batch(BatchError),
}

impl From<BatchError> for StepError {
    fn from(error: BatchError) -> StepError {
        StepError::Batch(error)
    }
}

/// Tables at which some game is played. Every call gives memory that nobody else
/// holds for each of the [`columns`](Facts::columns), in their order.
pub trait AnyTables: Send {
    fn facts(&self) -> &Facts;
    fn pool(&self) -> &Arc<Pool>;
    /// The rows as they stand now, with no result.
    fn observe(&mut self) -> Result<Vec<Lent>, StepError>;
    fn step(&mut self, actions: &[i64]) -> Result<Vec<Lent>, StepError>;
    /// Gives up the game at every table and deals the next one.
    fn deal_again(&mut self) -> Result<Vec<Lent>, StepError>;
    fn random_actions(&self, actions: &mut [i64]) -> Result<(), StepError>;
}

struct Tables<G: Game, E> {
    batch: Batch<G, E>,
    facts: Facts,
    pool: Arc<Pool>,
    units_per_point: u32,
    // What the engine writes in another form than Python gets it.
    seats: Vec<u8>,
    done: Vec<bool>,
    /// The number of the game at each table.
    games: Vec<i64>,
}

impl<G: Game, E: Encoder<G>> Tables<G, E> {
    fn rows(
        &mut self,
        write: impl FnOnce(&mut Batch<G, E>, &mut Out<'_>) -> Result<(), BatchError>,
    ) -> Result<Vec<Lent>, StepError> {
        // Before anything moves, because there may be none.
        let mut memory = self.pool.take().map_err(StepError::Full)?;
        let [observation, mask, player, rewards, units, terminated, truncated, finals, final_game, env_id, game_number] =
            memory.as_mut_slice()
        else {
            unreachable!("eleven columns, as in `facts`");
        };
        // The engine leaves this one alone where no game ended, and nobody writes the
        // other one yet. Both may hold old numbers.
        finals.floats().fill(0.0);
        truncated.truths();
        let mut out = Out {
            observations: observation.floats(),
            masks: mask.truths(),
            seats: &mut self.seats,
            done: &mut self.done,
            returns: units.whole(),
            finals: Some(finals.floats()),
        };
        write(&mut self.batch, &mut out)?;
        for (player, &seat) in player.whole().iter_mut().zip(&self.seats) {
            *player = i64::from(seat);
        }
        for (reward, &units) in rewards.floats().iter_mut().zip(&*units.whole()) {
            *reward = units as f32 / self.units_per_point as f32;
        }
        terminated.truths().copy_from_slice(&self.done);
        let (env_id, final_game) = (env_id.whole(), final_game.whole());
        for (row, game) in self.games.iter_mut().enumerate() {
            env_id[row] = whole(row);
            final_game[row] = if self.done[row] { *game } else { -1 };
            *game = whole(self.batch.number(row).game);
        }
        game_number.whole().copy_from_slice(&self.games);
        Ok(memory)
    }
}

impl<G: Game, E: Encoder<G>> AnyTables for Tables<G, E> {
    fn facts(&self) -> &Facts {
        &self.facts
    }

    fn pool(&self) -> &Arc<Pool> {
        &self.pool
    }

    fn observe(&mut self) -> Result<Vec<Lent>, StepError> {
        self.rows(|batch, out| batch.observe(out))
    }

    fn step(&mut self, actions: &[i64]) -> Result<Vec<Lent>, StepError> {
        self.rows(|batch, out| batch.step(actions, out))
    }

    fn deal_again(&mut self) -> Result<Vec<Lent>, StepError> {
        let tables = self.games.len();
        self.rows(|batch, out| {
            (0..tables).try_for_each(|table| batch.reset(table, None))?;
            batch.observe(out)
        })
    }

    fn random_actions(&self, actions: &mut [i64]) -> Result<(), StepError> {
        Ok(self.batch.random_actions(actions)?)
    }
}

fn whole(number: impl TryInto<i64>) -> i64 {
    let number = number.try_into().ok();
    number.expect("tables and games are numbered far below 2^63")
}

/// Whether the system has so many bytes. Linux may promise more than there are and
/// then end the program, so the promise alone does not count there.
fn system_gives(bytes: u128) -> bool {
    let free = [machine_has_free(), container_has_free()];
    free.into_iter().flatten().all(|free| bytes < free)
        && usize::try_from(bytes)
            .is_ok_and(|bytes| Vec::<u8>::new().try_reserve_exact(bytes).is_ok())
}

/// On Linux.
fn machine_has_free() -> Option<u128> {
    let kilobytes = entry("/proc/meminfo", "MemAvailable:")?;
    Some(kilobytes * 1024)
}

/// In a Linux container that has a limit. Files that were read count as used, but
/// the system takes their memory back when it is needed.
fn container_has_free() -> Option<u128> {
    let limit = entry("/sys/fs/cgroup/memory.max", "")?;
    let used = entry("/sys/fs/cgroup/memory.current", "")?;
    let files = entry("/sys/fs/cgroup/memory.stat", "inactive_file ")?;
    Some(limit.saturating_sub(used.saturating_sub(files)))
}

/// The number after this name in a file of the system.
fn entry(file: &str, name: &str) -> Option<u128> {
    let text = std::fs::read_to_string(file).ok()?;
    let rest = text.lines().find_map(|line| line.strip_prefix(name))?;
    rest.trim().trim_end_matches(" kB").parse().ok()
}

/// Sets up tables for the game that it is shown.
pub struct SetUp {
    pub tables: u32,
    /// One for all tables, or one for each.
    pub seeds: Vec<u64>,
    pub origin: Origin,
    /// The number of the first table, if all have the same seed.
    pub first_env: u32,
    pub first_game: u64,
    pub units_per_point: u32,
}

pub enum SetUpError {
    /// So many bytes are needed at least.
    Memory(u128),
    Batch(BatchError),
}

impl GameVisitor for SetUp {
    type Out = Result<Box<dyn AnyTables>, SetUpError>;

    fn visit<G: Game, E: Encoder<G> + 'static>(self, game: G, encoder: E) -> Self::Out {
        let facts = facts(&game, &encoder);
        // Without memory, Rust or Linux ends the whole program, so ask first for all
        // that may ever be used.
        let states = u128::from(self.tables) * size_of::<G::State>() as u128;
        let columns = facts.columns.iter();
        let sizes = columns.map(|column| self.tables as usize * column.row_bytes());
        let pool = Pool::new(sizes.collect(), |limit| system_gives(states + limit))
            .map_err(|least| SetUpError::Memory(states + least))?;
        let counter = |table: u32| {
            let (seed, env) = match self.seeds.as_slice() {
                [seed] => (*seed, self.first_env + table),
                seeds => (seeds[table as usize], 0),
            };
            GameCounter::resume(RootKey::from_seed(seed), self.origin, env, self.first_game)
        };
        let counters: Vec<_> = (0..self.tables).map(counter).collect();
        let rows = counters.len();
        let batch = Batch::new(game, encoder, counters, &[]).map_err(SetUpError::Batch)?;
        Ok(Box::new(Tables {
            games: (0..rows).map(|row| whole(batch.number(row).game)).collect(),
            batch,
            facts,
            pool,
            units_per_point: self.units_per_point,
            seats: vec![0; rows],
            done: vec![false; rows],
        }))
    }
}

fn facts<G: Game, E: Encoder<G>>(game: &G, encoder: &E) -> Facts {
    let actions = (0..game.action_count()).map(|index| {
        let mut name = String::new();
        game.action_name(Actor::Seat(Seat::new(0)), Action::new(index), &mut name);
        name
    });
    let (observation, seats) = (encoder.shape().to_vec(), game.seats());
    let column = |name, kind, shape: &[usize]| Column {
        name,
        kind,
        shape: shape.to_vec(),
    };
    Facts {
        columns: vec![
            column("observation", FLOAT, &observation),
            column("action_mask", TRUTH, &[game.action_count()]),
            column("current_player", WHOLE, &[]),
            column("rewards", FLOAT, &[seats]),
            column("reward_units", WHOLE, &[seats]),
            column("terminated", TRUTH, &[]),
            column("truncated", TRUTH, &[]),
            column(
                "final_observation",
                FLOAT,
                &[&[seats], &observation[..]].concat(),
            ),
            column("final_game_number", WHOLE, &[]),
            column("env_id", WHOLE, &[]),
            column("game_number", WHOLE, &[]),
        ],
        actions: actions.collect(),
    }
}
