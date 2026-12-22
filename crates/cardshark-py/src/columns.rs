//! Everything that a step shows, for a game that is known only while the program
//! runs. Nothing here knows Python, so that the tests of the engine can include
//! this file and play it with games that no user gets.

use std::cell::UnsafeCell;
use std::mem::size_of;

use cardshark_batch::{Batch, BatchError, LegalAction, Out};
use cardshark_core::game::{Action, Actor, Game, GameVisitor, Seat};
use cardshark_core::rng::{GameCounter, Origin, RootKey};
use cardshark_core::view::Encoder;

/// Set-up asks for memory for so many steps. Somebody who still looks at the last
/// two needs a third piece for the next one, and one more is to spare.
pub const LEAST_STEPS: usize = 4;

/// The memory of one column. `u64` keeps every type in it aligned.
#[derive(Default)]
pub struct Memory {
    cells: Box<[UnsafeCell<u64>]>,
    bytes: usize,
}

// SAFETY: Rust reads and writes only through `&mut self`. Once Python holds the
// memory, Rust never looks at it again; what Python's threads do to an array at
// the same time is up to them, as with every NumPy array.
unsafe impl Sync for Memory {}

impl Memory {
    /// Filled with zeros. `None` if the system does not give so much.
    pub fn new(bytes: usize) -> Option<Memory> {
        let count = bytes.div_ceil(size_of::<u64>());
        let mut cells = Vec::new();
        cells.try_reserve_exact(count).ok()?;
        cells.resize_with(count, || UnsafeCell::new(0));
        Some(Memory {
            cells: cells.into_boxed_slice(),
            bytes,
        })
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
    pub fn row_bytes(&self) -> usize {
        self.shape.iter().product::<usize>() * self.kind.1
    }
}

/// What is true of a game for as long as it is played.
pub struct Facts {
    pub columns: Vec<Column>,
    pub actions: Vec<String>,
}

/// The number of a game that is not over, and the actions taken in it so far.
pub type Unfinished = (u64, Vec<i64>);

/// Tables at which some game is played. Every step is written into `memory`, which
/// has one piece for each of the [`columns`](Facts::columns), in their order.
/// Whatever the pieces held before is gone afterwards.
pub trait AnyTables: Send {
    fn facts(&self) -> &Facts;
    /// The rows as they stand now, with no result.
    fn observe(&mut self, memory: &mut [&mut Memory]) -> Result<(), BatchError>;
    fn step(&mut self, actions: &[i64], memory: &mut [&mut Memory]) -> Result<(), BatchError>;
    /// Gives up the game at every table and deals the next one.
    fn deal_again(&mut self, memory: &mut [&mut Memory]) -> Result<(), BatchError>;
    fn random_actions(&self, actions: &mut [i64]) -> Result<(), BatchError>;
    /// For each row, the key of what the deciding seat knows now.
    fn info_state_key(&mut self) -> Result<Vec<Vec<u8>>, BatchError>;
    /// For each row, what the deciding seat may do now.
    fn legal_actions(&self) -> Result<Vec<Vec<LegalAction>>, BatchError>;
    /// For each row, what [`SetUp`] needs to go on with its game.
    fn unfinished(&self) -> Result<Vec<Unfinished>, BatchError>;
}

struct Tables<G: Game, E> {
    batch: Batch<G, E>,
    facts: Facts,
    units_per_point: u32,
    /// Kept here, because Python gets it in another form.
    done: Vec<bool>,
    /// The number of the game at each table.
    games: Vec<i64>,
}

impl<G: Game, E: Encoder<G>> Tables<G, E> {
    fn rows(
        &mut self,
        memory: &mut [&mut Memory],
        write: impl FnOnce(&mut Batch<G, E>, &mut Out<'_>) -> Result<(), BatchError>,
    ) -> Result<(), BatchError> {
        let [observation, mask, player, rewards, units, terminated, truncated, finals, final_game, env_id, game_number] =
            memory
        else {
            unreachable!("eleven columns, as in `facts`");
        };
        // `Game::returns` and `Encoder::encode` promise to write every number. But the
        // engine writes no final observation where no game ended, and nobody writes
        // `truncated` yet.
        finals.floats().fill(0.0);
        truncated.truths();
        let mut out = Out {
            observations: observation.floats(),
            masks: mask.truths(),
            seats: player.whole(),
            done: &mut self.done,
            returns: units.whole(),
            finals: Some(finals.floats()),
        };
        write(&mut self.batch, &mut out)?;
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
        Ok(())
    }
}

impl<G: Game, E: Encoder<G>> AnyTables for Tables<G, E> {
    fn facts(&self) -> &Facts {
        &self.facts
    }

    fn observe(&mut self, memory: &mut [&mut Memory]) -> Result<(), BatchError> {
        self.rows(memory, |batch, out| batch.observe(out))
    }

    fn step(&mut self, actions: &[i64], memory: &mut [&mut Memory]) -> Result<(), BatchError> {
        self.rows(memory, |batch, out| batch.step(actions, out))
    }

    fn deal_again(&mut self, memory: &mut [&mut Memory]) -> Result<(), BatchError> {
        for table in 0..self.games.len() {
            self.batch.reset(table, None)?;
        }
        self.observe(memory)
    }

    fn random_actions(&self, actions: &mut [i64]) -> Result<(), BatchError> {
        self.batch.random_actions(actions)
    }

    fn info_state_key(&mut self) -> Result<Vec<Vec<u8>>, BatchError> {
        let tables = 0..self.games.len();
        tables.map(|at| self.batch.info_state_key(at)).collect()
    }

    fn legal_actions(&self) -> Result<Vec<Vec<LegalAction>>, BatchError> {
        let tables = 0..self.games.len();
        tables.map(|at| self.batch.legal_actions(at)).collect()
    }

    fn unfinished(&self) -> Result<Vec<Unfinished>, BatchError> {
        let tables = 0..self.games.len();
        let table = |at| Ok((self.batch.number(at).game, self.batch.unfinished(at)?));
        tables.map(table).collect()
    }
}

fn whole(number: impl TryInto<i64>) -> i64 {
    let number = number.try_into().ok();
    number.expect("tables and games are numbered far below 2^63")
}

/// Whether the system has so many bytes. Linux may promise more than there are and
/// then end the program, so the promise alone does not count there.
pub fn system_gives(bytes: u128) -> bool {
    system_has_free().is_none_or(|free| bytes < free)
        && usize::try_from(bytes)
            .is_ok_and(|bytes| Vec::<u8>::new().try_reserve_exact(bytes).is_ok())
}

/// On Linux, and less in a container that has a limit. Files that were read count
/// as used there, but the system takes their memory back when it is needed.
pub fn system_has_free() -> Option<u128> {
    let machine = entry("/proc/meminfo", "MemAvailable:").map(|kilobytes| kilobytes * 1024);
    let container = || {
        let limit = entry("/sys/fs/cgroup/memory.max", "")?;
        let used = entry("/sys/fs/cgroup/memory.current", "")?;
        let files = entry("/sys/fs/cgroup/memory.stat", "inactive_file ")?;
        Some(limit.saturating_sub(used.saturating_sub(files)))
    };
    [machine, container()].into_iter().flatten().min()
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
    /// The game that each table goes on with, instead of `first_game`.
    pub unfinished: Option<Vec<Unfinished>>,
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
        // Without memory, Rust or Linux ends the whole program, so ask first.
        let row: usize = facts.columns.iter().map(Column::row_bytes).sum();
        let needed = u128::from(self.tables) * (LEAST_STEPS * row + size_of::<G::State>()) as u128;
        if !system_gives(needed) {
            return Err(SetUpError::Memory(needed));
        }
        let unfinished = self.unfinished.as_deref();
        let counter = |table: u32| {
            let (seed, env) = match self.seeds.as_slice() {
                [seed] => (*seed, self.first_env + table),
                seeds => (seeds[table as usize], 0),
            };
            let game = unfinished.map_or(self.first_game, |games| games[table as usize].0);
            GameCounter::resume(RootKey::from_seed(seed), self.origin, env, game)
        };
        let counters: Vec<_> = (0..self.tables).map(counter).collect();
        let rows = counters.len();
        let mut batch = Batch::new(game, encoder, counters, &[]).map_err(SetUpError::Batch)?;
        for (at, (_, actions)) in unfinished.into_iter().flatten().enumerate() {
            batch.replay(at, actions).map_err(SetUpError::Batch)?;
        }
        Ok(Box::new(Tables {
            games: (0..rows).map(|row| whole(batch.number(row).game)).collect(),
            batch,
            facts,
            units_per_point: self.units_per_point,
            done: vec![false; rows],
        }))
    }
}

pub fn facts<G: Game, E: Encoder<G>>(game: &G, encoder: &E) -> Facts {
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
