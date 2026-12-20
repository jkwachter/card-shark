//! Memory for the columns of a step. It is made once and used again, but never
//! while somebody holds it.
//!
//! All of this happens under the GIL, and no Python code runs meanwhile. So nobody
//! ever waits for the lock: not an array that Python frees in the middle of a call
//! of ours, and not the child of a `fork`.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};

use super::columns::{system_gives, Memory, LEAST_STEPS};

/// So much may be held and free together, or the arrays of a few steps if those
/// are more.
const USUAL_LIMIT: usize = 256_000_000;

/// Memory for all columns of the steps at some tables.
pub struct Pool {
    /// Bytes of each column.
    sizes: Vec<usize>,
    limit: usize,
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
    /// So many bytes may be held.
    pub limit: usize,
    /// So many steps may be held with all their columns.
    pub whole_steps: usize,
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
    pub fn new(sizes: Vec<usize>) -> Arc<Pool> {
        Arc::new(Pool {
            limit: USUAL_LIMIT.max(LEAST_STEPS * sizes.iter().sum::<usize>()),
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
            if held.bytes + free + new > self.limit {
                // Much of one column was held before, and now much of another is.
                shelves.free.iter_mut().for_each(Vec::clear);
                new = missing(&shelves.free);
                if held.bytes + new > self.limit {
                    return Err(Full::Limit(held));
                }
            }
            if !system_gives(new as u128) {
                return Err(Full::System(new));
            }
            for (&size, free) in self.sizes.iter().zip(&mut shelves.free) {
                if free.is_empty() {
                    free.push(Memory::new(size).ok_or(Full::System(size))?);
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

    fn count(&self, shelves: &Shelves) -> Held {
        let bytes = self.sizes.iter().zip(&shelves.held);
        let bytes: Vec<_> = bytes.map(|(size, count)| size * count).collect();
        Held {
            steps: shelves.held.iter().copied().max().unwrap_or(0),
            largest: (0..bytes.len()).max_by_key(|&at| bytes[at]).unwrap_or(0),
            bytes: bytes.iter().sum(),
            limit: self.limit,
            whole_steps: self.limit / self.sizes.iter().sum::<usize>(),
        }
    }

    /// What is held, if it is more than half of what may be.
    pub fn more_than_half(&self) -> Option<Held> {
        let held = self.count(&self.shelves());
        (held.bytes > self.limit / 2).then_some(held)
    }
}

impl Drop for Lent {
    fn drop(&mut self) {
        if let Some(home) = self.home.upgrade() {
            let mut shelves = home.shelves();
            shelves.held[self.column] -= 1;
            shelves.free[self.column].push(std::mem::take(&mut self.memory));
        }
    }
}
