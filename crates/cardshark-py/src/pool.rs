//! Memory for the columns of a step. It is made once and used again, but never
//! while somebody holds it. Nothing here knows Python.

use std::ops::{Deref, DerefMut};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};

use super::columns::Memory;

/// So much may be held at least: 4,096 tables with everything that belongs to
/// them shall not need more.
const USUAL_LIMIT: u128 = 256_000_000;
/// Somebody who still looks at the last two steps needs a third piece for the
/// next one. One more is to spare.
const STEPS: u128 = 4;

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

/// So much is held: the arrays of so many steps, with so many bytes.
#[derive(Clone, Copy, Debug)]
pub struct Held {
    pub steps: usize,
    pub bytes: usize,
    pub limit: usize,
}

/// The memory of one column of one step. It goes back when this is dropped.
pub struct Lent {
    /// Always there until then.
    memory: Option<Memory>,
    column: usize,
    /// Gone if the tables are.
    home: Weak<Pool>,
}

impl Pool {
    /// The most that may be held if `fits` says that the system gives so many
    /// bytes, or the least that is needed if it does not give that either.
    pub fn new(sizes: Vec<usize>, fits: impl Fn(u128) -> bool) -> Result<Arc<Pool>, u128> {
        let least = STEPS * sizes.iter().map(|&bytes| bytes as u128).sum::<u128>();
        let limits = [USUAL_LIMIT.max(least), least];
        let limit = limits.into_iter().find(|&limit| fits(limit));
        Ok(Arc::new(Pool {
            limit: limit.and_then(|it| it.try_into().ok()).ok_or(least)?,
            shelves: Mutex::new(Shelves {
                free: sizes.iter().map(|_| Vec::new()).collect(),
                held: vec![0; sizes.len()],
            }),
            sizes,
        }))
    }

    /// Nothing that happens under this lock waits for Python.
    fn shelves(&self) -> MutexGuard<'_, Shelves> {
        self.shelves.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Memory for every column of one step. What it holds is old, or zero if it is
    /// new. Says how much is held if that is all there may be.
    pub fn take(self: &Arc<Pool>) -> Result<Vec<Lent>, Held> {
        let mut shelves = self.shelves();
        let held = self.count(&shelves);
        let columns = || self.sizes.iter().zip(&shelves.free);
        let free: usize = columns().map(|(size, free)| size * free.len()).sum();
        let missing = columns().filter(|(_, free)| free.is_empty());
        let missing: usize = missing.map(|(size, _)| size).sum();
        if held.bytes + free + missing > self.limit {
            // Much of one column was held before, and now much of another is.
            shelves.free.iter_mut().for_each(Vec::clear);
            if held.bytes + self.sizes.iter().sum::<usize>() > self.limit {
                return Err(held);
            }
        }
        let lend = |(column, &size): (usize, &usize)| {
            shelves.held[column] += 1;
            Lent {
                memory: Some(
                    shelves.free[column]
                        .pop()
                        .unwrap_or_else(|| Memory::new(size)),
                ),
                column,
                home: Arc::downgrade(self),
            }
        };
        Ok(self.sizes.iter().enumerate().map(lend).collect())
    }

    fn count(&self, shelves: &Shelves) -> Held {
        let bytes = self.sizes.iter().zip(&shelves.held);
        Held {
            steps: shelves.held.iter().copied().max().unwrap_or(0),
            bytes: bytes.map(|(size, count)| size * count).sum(),
            limit: self.limit,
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
        if let (Some(home), Some(memory)) = (self.home.upgrade(), self.memory.take()) {
            let mut shelves = home.shelves();
            shelves.held[self.column] -= 1;
            shelves.free[self.column].push(memory);
        }
    }
}

impl Deref for Lent {
    type Target = Memory;

    fn deref(&self) -> &Memory {
        self.memory.as_ref().expect("there until it is dropped")
    }
}

impl DerefMut for Lent {
    fn deref_mut(&mut self) -> &mut Memory {
        self.memory.as_mut().expect("there until it is dropped")
    }
}
