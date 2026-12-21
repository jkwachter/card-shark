//! Memory for the columns of a step. It is made once and used again, but never
//! while somebody holds it.
//!
//! All of this happens under the GIL, and no Python code runs meanwhile. So nobody
//! ever waits for the lock: not an array that Python frees in the middle of a call
//! of ours, and not the child of a `fork`.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};

use super::columns::{system_gives, system_has_free, Memory, LEAST_STEPS};

/// An eighth of what is free at the start stays for the rest of the program.
/// Whoever holds more than half of it, or this where the
/// system does not say, may not know it. No usual rollout is so long.
const MUCH: usize = 1_000_000_000;
const MANY_STEPS: usize = 1024;

/// Memory for all columns of the steps at some tables.
pub struct Pool {
    /// Bytes of each column.
    sizes: Vec<usize>,
    /// So many bytes may be held and free together, if the user has set a limit.
    limit: usize,
    /// Above this it is time for a warning.
    much: usize,
    /// So much the system keeps for the rest of the program.
    reserve: u128,
    shelves: Mutex<Shelves>,
}

/// One entry for each column.
struct Shelves {
    free: Vec<Vec<Memory>>,
    held: Vec<usize>,
}

/// What somebody holds.
pub struct Held {
    /// At least one array of so many steps.
    pub steps: usize,
    pub bytes: usize,
    /// The column that uses the most memory.
    pub largest: usize,
}

/// Why there is no memory for another step.
pub enum Full {
    Limit(Held),
    /// The system does not give so many bytes.
    System(usize),
}

/// The memory of one column of one step. It goes back when this is dropped, or to
/// the system if the tables are gone.
pub struct Lent {
    pub memory: Memory,
    column: usize,
    home: Weak<Pool>,
}

impl Pool {
    pub fn new(sizes: Vec<usize>, limit: Option<usize>) -> Arc<Pool> {
        let free = system_has_free();
        let half = free.map(|free| usize::try_from(free / 2).unwrap_or(usize::MAX));
        let usual = half
            .unwrap_or(MUCH)
            .max(LEAST_STEPS * sizes.iter().sum::<usize>());
        Arc::new(Pool {
            limit: limit.unwrap_or(usize::MAX),
            much: limit.map_or(usual, |limit| limit / 2),
            reserve: free.unwrap_or(0) / 8,
            shelves: Mutex::new(Shelves {
                free: sizes.iter().map(|_| Vec::new()).collect(),
                held: vec![0; sizes.len()],
            }),
            sizes,
        })
    }

    fn shelves(&self) -> MutexGuard<'_, Shelves> {
        self.shelves.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Memory for every column of one step. It may hold old numbers.
    pub fn take(self: &Arc<Pool>) -> Result<Vec<Lent>, Full> {
        let shelves = &mut *self.shelves();
        let missing = |free: &[Vec<Memory>]| -> usize {
            let columns = self.sizes.iter().zip(free);
            columns
                .filter(|(_, f)| f.is_empty())
                .map(|(size, _)| size)
                .sum()
        };
        let mut new = missing(&shelves.free);
        if new > 0 {
            let held = self.count(shelves);
            let free = self.sizes.iter().zip(&shelves.free);
            let free: usize = free.map(|(size, free)| size * free.len()).sum();
            if held.bytes + free + new > self.limit || !self.gives(new, shelves) {
                // Much of one column was held before, and now much of another is.
                shelves.free.iter_mut().for_each(Vec::clear);
                new = missing(&shelves.free);
                if held.bytes + new > self.limit {
                    return Err(Full::Limit(held));
                }
                if !self.gives(new, shelves) {
                    return Err(Full::System(new));
                }
            }
        }
        let lend = |(column, free): (usize, &mut Vec<Memory>)| Lent {
            memory: free.pop().expect("one of each column is free now"),
            column,
            home: Arc::downgrade(self),
        };
        shelves.held.iter_mut().for_each(|count| *count += 1);
        Ok(shelves.free.iter_mut().enumerate().map(lend).collect())
    }

    /// New memory where none is free, `new` bytes. Says whether the system gave it.
    fn gives(&self, new: usize, shelves: &mut Shelves) -> bool {
        if !system_gives(new as u128 + self.reserve) {
            return false;
        }
        let mut columns = self.sizes.iter().zip(&mut shelves.free);
        columns.all(|(&size, free)| {
            if free.is_empty() {
                free.extend(Memory::new(size));
            }
            !free.is_empty()
        })
    }

    fn count(&self, shelves: &Shelves) -> Held {
        let bytes = self.sizes.iter().zip(&shelves.held);
        let bytes: Vec<_> = bytes.map(|(size, count)| size * count).collect();
        Held {
            steps: shelves.held.iter().copied().max().unwrap_or(0),
            largest: (0..bytes.len()).max_by_key(|&at| bytes[at]).unwrap_or(0),
            bytes: bytes.iter().sum(),
        }
    }

    /// How many pieces of each column are free, and how many are held.
    #[cfg(test)]
    #[allow(
        dead_code,
        reason = "for the test in cardshark-batch, not for the binding's own"
    )]
    pub fn counts(&self) -> (Vec<usize>, Vec<usize>) {
        let shelves = self.shelves();
        (
            shelves.free.iter().map(Vec::len).collect(),
            shelves.held.clone(),
        )
    }

    /// What is held, if that is much or long.
    pub fn much(&self) -> Option<Held> {
        let held = self.count(&self.shelves());
        (held.bytes > self.much || held.steps > MANY_STEPS).then_some(held)
    }
}

impl Drop for Lent {
    fn drop(&mut self) {
        if let Some(home) = self.home.upgrade() {
            // Beyond a few steps it goes back to the system, after the lock.
            let memory = std::mem::take(&mut self.memory);
            let mut shelves = home.shelves();
            shelves.held[self.column] -= 1;
            if shelves.free[self.column].len() < LEAST_STEPS {
                shelves.free[self.column].push(memory);
            }
        }
    }
}
