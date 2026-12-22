//! The engine for Python. It is not for users: the package `cardshark` wraps it.

mod columns;
mod pool;
mod situation;
mod solver;
mod spec;

use std::ffi::{c_int, CString};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Mutex, MutexGuard, TryLockError};

use cardshark_batch::{BatchError, LegalAction, Refusal};
use cardshark_core::rng::Origin;
use cardshark_games::visit_game;
use pyo3::buffer::PyBuffer;
use pyo3::exceptions::{PyMemoryError, PyRuntimeError, PyUserWarning, PyValueError};
use pyo3::types::{IntoPyDict, PyBytes, PyDict, PyString, PyTuple};
use pyo3::{ffi, intern, prelude::*};

use columns::{AnyTables, Memory, SetUp, SetUpError, Unfinished};
use pool::{Full, Lent, Pool};
use spec::choose;

const BUSY: &str = "another thread is using this environment. Give each thread its own";
const BROKEN: &str = "an earlier call stopped halfway, so some tables have moved and others have \
                      not. Make a new environment";

/// The format of `Tables.unfinished`. A field more or less needs a new number.
const UNFINISHED_FORMAT: u64 = 1;

/// The memory of one column, for as long as an array shows it.
#[pyclass(frozen)]
struct Column(Lent);

#[pymethods]
impl Column {
    // SAFETY: Python calls this with a view that it wants filled.
    unsafe fn __getbuffer__(
        slf: Bound<'_, Self>,
        view: *mut ffi::Py_buffer,
        flags: c_int,
    ) -> PyResult<()> {
        let memory = &slf.get().0.memory;
        let bytes = isize::try_from(memory.bytes()).expect("no memory is larger");
        // SAFETY: the view keeps this object, and the object its memory, which
        // never moves. `Memory` says why Python may write to it.
        let failed = unsafe {
            let pointer = memory.pointer().cast();
            ffi::PyBuffer_FillInfo(view, slf.as_ptr(), pointer, bytes, 0, flags)
        };
        if failed != 0 {
            return Err(PyErr::fetch(slf.py()));
        }
        Ok(())
    }
}

/// How a column becomes an array.
struct Array {
    name: Py<PyString>,
    dtype: Py<PyAny>,
    shape: Py<PyTuple>,
}

/// Tables at which the same game is played.
#[pyclass(frozen)]
struct Tables {
    /// Nobody waits for this lock: one thread could hold it and wait for the GIL,
    /// and the other the other way round.
    tables: Mutex<Box<dyn AnyTables>>,
    pool: Arc<Pool>,
    /// Whether the user knows that much memory is held.
    warned: AtomicBool,
    /// Whether the tables have moved and nobody has seen it.
    lost: AtomicBool,
    max_held_mb: Option<usize>,
    count: usize,
    arrays: Vec<Array>,
    asarray: Py<PyAny>,
    frombuffer: Py<PyAny>,
}

#[pymethods]
impl Tables {
    /// One seed for all tables, or one for each. Whoever calls this has checked
    /// that there are tables, and that their numbers and seeds fit. With what
    /// `unfinished` gave, the tables go on with those games and not with
    /// `first_game`; if one does not fit, this is a `ValueError`.
    #[new]
    #[pyo3(signature = (game_id, options, tables, seeds, origin, first_env, first_game, max_held_mb=None, unfinished=None))]
    #[expect(clippy::too_many_arguments, reason = "`make` names them all")]
    fn new(
        py: Python<'_>,
        game_id: &str,
        options: &Bound<'_, PyDict>,
        tables: u32,
        seeds: Vec<u64>,
        origin: &str,
        first_env: u32,
        first_game: u64,
        max_held_mb: Option<usize>,
        unfinished: Option<Bound<'_, PyAny>>,
    ) -> PyResult<Self> {
        let (game, variant) = choose(game_id, options)?;
        let unfinished = unfinished
            .map(|saved| read_unfinished(&saved, tables as usize))
            .transpose()?;
        let origin = match origin {
            "training" => Origin::Training,
            "evaluation" => Origin::Evaluation,
            _ => return Err(PyValueError::new_err(format!("no such origin: {origin:?}"))),
        };
        let set_up = SetUp {
            tables,
            seeds,
            origin,
            first_env,
            first_game,
            unfinished,
            units_per_point: game.metadata(&variant).return_scale,
        };
        let made = py.detach(|| visit_game(&variant, set_up));
        let made = made.map_err(|error| match error {
            SetUpError::Memory(bytes) => PyMemoryError::new_err(format!(
                "{tables} tables of {game_id} need at least {} GB, which the system does not give. Use \
                 fewer tables",
                bytes.div_ceil(1_000_000_000)
            )),
            SetUpError::Batch(error) => PyValueError::new_err(error.to_string()),
        })?;
        let (facts, numpy) = (made.facts(), py.import("numpy")?);
        let array = |column: &columns::Column| {
            let shape = [&[tables as usize], &column.shape[..]].concat();
            Ok(Array {
                name: PyString::intern(py, column.name).unbind(),
                dtype: numpy.call_method1("dtype", (column.kind.0,))?.unbind(),
                shape: PyTuple::new(py, shape)?.unbind(),
            })
        };
        let columns = facts.columns.iter();
        let sizes = columns.map(|column| tables as usize * column.row_bytes());
        let sizes: Vec<_> = sizes.collect();
        // Whoever makes a step still holds the one before it.
        let least = (2 * sizes.iter().sum::<usize>()).div_ceil(1_000_000);
        if let Some(limit) = max_held_mb.filter(|&limit| limit < least) {
            return Err(PyValueError::new_err(format!(
                "max_held_mb is {limit}, but must be at least {least}, which two steps of {tables} \
                 tables use"
            )));
        }
        let limit = max_held_mb.map(|limit| limit.saturating_mul(1_000_000));
        Ok(Tables {
            max_held_mb,
            count: tables as usize,
            arrays: facts.columns.iter().map(array).collect::<PyResult<_>>()?,
            asarray: numpy.getattr("asarray")?.unbind(),
            frombuffer: numpy.getattr("frombuffer")?.unbind(),
            pool: Pool::new(sizes, limit),
            warned: AtomicBool::new(false),
            lost: AtomicBool::new(false),
            tables: Mutex::new(made),
        })
    }

    /// The rows as they stand now: after the start, game 0 of every table.
    fn observe<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyDict>> {
        self.rows(py, |tables, memory| tables.observe(memory))
    }

    /// Gives up the game at every table and deals the next one.
    fn deal_again<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyDict>> {
        self.rows(py, |tables, memory| tables.deal_again(memory))
    }

    /// One action for each row. If one is not legal, nothing moves.
    fn step<'py>(
        &self,
        py: Python<'py>,
        actions: &Bound<'py, PyAny>,
    ) -> PyResult<Bound<'py, PyDict>> {
        let actions = self.whole_numbers(actions)?;
        self.rows(py, |tables, memory| tables.step(&actions, memory))
    }

    /// A legal action for each row, each equally likely. The same seed gives the
    /// same ones.
    fn random_actions(&self, py: Python<'_>) -> PyResult<Vec<i64>> {
        let mut actions = vec![0; self.count];
        let tables = self.lock()?;
        self.run(py, tables, |tables| tables.random_actions(&mut actions))?;
        Ok(actions)
    }

    /// For each row, the key of what the deciding seat knows now.
    fn info_state_key<'py>(&self, py: Python<'py>) -> PyResult<Vec<Bound<'py, PyBytes>>> {
        let keys = self.run(py, self.lock()?, |tables| tables.info_state_key())?;
        Ok(keys.iter().map(|key| PyBytes::new(py, key)).collect())
    }

    /// For each row, the number of each action that is legal now, by its word.
    fn legal_actions<'py>(&self, py: Python<'py>) -> PyResult<Vec<Bound<'py, PyDict>>> {
        let legal = self.run(py, self.lock()?, |tables| tables.legal_actions())?;
        legal.iter().map(|legal| words(py, legal)).collect()
    }

    /// The game at each table and the actions taken in it, to set up tables that
    /// go on alike. **For training only:** with the seed it gives away every hand,
    /// so it belongs in a checkpoint and never in a learner, a log or a model.
    fn unfinished<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyDict>> {
        let games = self.run(py, self.lock()?, |tables| tables.unfinished())?;
        let (game, actions): (Vec<_>, Vec<_>) = games.into_iter().unzip();
        let saved = PyDict::new(py);
        saved.set_item("format", UNFINISHED_FORMAT)?;
        saved.set_item("game", game)?;
        saved.set_item("actions", actions)?;
        Ok(saved)
    }
}

impl Tables {
    fn lock(&self) -> PyResult<MutexGuard<'_, Box<dyn AnyTables>>> {
        let text = match self.tables.try_lock() {
            Ok(tables) if !self.lost.load(Relaxed) => return Ok(tables),
            Err(TryLockError::WouldBlock) => BUSY,
            // The engine panicked while it held the lock, or a step was lost.
            _ => BROKEN,
        };
        Err(PyRuntimeError::new_err(text))
    }

    /// Works on the tables while other Python threads go on.
    fn run<T: Send>(
        &self,
        py: Python<'_>,
        mut tables: MutexGuard<'_, Box<dyn AnyTables>>,
        work: impl FnOnce(&mut dyn AnyTables) -> Result<T, BatchError> + Send,
    ) -> PyResult<T> {
        let working = &mut **tables;
        let done = py.detach(move || work(working));
        drop(tables);
        done.map_err(|error| match error {
            BatchError::Refused(refusal) => {
                Self::illegal(py, &refusal).unwrap_or_else(|error| error)
            }
            BatchError::Broken => PyRuntimeError::new_err(BROKEN),
            error => PyRuntimeError::new_err(error.to_string()),
        })
    }

    /// What `work` writes, as arrays.
    fn rows<'py>(
        &self,
        py: Python<'py>,
        work: impl FnOnce(&mut dyn AnyTables, &mut [&mut Memory]) -> Result<(), BatchError> + Send,
    ) -> PyResult<Bound<'py, PyDict>> {
        self.warn(py)?;
        let mut tables = self.lock()?;
        let mut taken = self.pool.take();
        if taken.is_err() {
            drop(tables);
            collect_garbage(py)?;
            tables = self.lock()?;
            taken = self.pool.take();
        }
        let mut lent = match taken {
            Ok(lent) => lent,
            Err(full) => return Err(self.full(py, full)?),
        };
        let mut memory: Vec<_> = lent.iter_mut().map(|lent| &mut lent.memory).collect();
        self.run(py, tables, |tables| work(tables, &mut memory))?;
        let step = self.arrays(py, lent);
        if step.is_err() {
            self.lost.store(true, Relaxed);
        }
        step
    }

    /// Tells the user once, before anything moves, that much memory is held.
    fn warn(&self, py: Python<'_>) -> PyResult<()> {
        if self.warned.load(Relaxed) || self.pool.much().is_none() {
            return Ok(());
        }
        collect_garbage(py)?;
        let Some(held) = self.pool.much() else {
            return Ok(());
        };
        self.warned.store(true, Relaxed);
        let text = format!(
            "you still hold arrays of {} earlier steps. They stay valid but use {} MB, mostly for {}. \
             Copy the rows you keep, or set max_held_mb to limit this",
            held.steps,
            megabytes(held.bytes),
            self.arrays[held.largest].name.bind(py)
        );
        // Level 3: the caller of a public method, which calls the binding through one helper.
        let class = py.get_type::<PyUserWarning>();
        PyErr::warn(py, &class, &CString::new(text)?, 3)
    }

    fn full(&self, py: Python<'_>, full: Full) -> PyResult<PyErr> {
        let held = match full {
            Full::Limit(held) => held,
            Full::System(bytes) => {
                return Ok(PyMemoryError::new_err(format!(
                    "the next step needs {} MB more, which the system does not give",
                    bytes.div_ceil(1_000_000)
                )))
            }
        };
        let text = format!(
            "you still hold arrays of {} earlier steps. They use {} MB, mostly for {}, and max_held_mb \
             is {}. Keep fewer steps, or only the fields you need, or raise max_held_mb",
            held.steps,
            megabytes(held.bytes),
            self.arrays[held.largest].name.bind(py),
            self.max_held_mb.unwrap_or_default()
        );
        let class = py.import("cardshark.errors")?.getattr("BuffersExhausted")?;
        Ok(PyErr::from_value(class.call1((text,))?))
    }

    fn arrays<'py>(&self, py: Python<'py>, memory: Vec<Lent>) -> PyResult<Bound<'py, PyDict>> {
        let step = PyDict::new(py);
        for (array, memory) in self.arrays.iter().zip(memory) {
            let flat = self
                .frombuffer
                .bind(py)
                .call1((Column(memory), &array.dtype))?;
            let shaped = flat.call_method1(intern!(py, "reshape"), (&array.shape,))?;
            step.set_item(&array.name, shaped)?;
        }
        Ok(step)
    }

    /// Copies the actions, because another thread could change the array during
    /// the step.
    fn whole_numbers(&self, actions: &Bound<'_, PyAny>) -> PyResult<Vec<i64>> {
        let py = actions.py();
        let actions = self.asarray.bind(py).call1((actions,))?;
        let shape = actions.getattr(intern!(py, "shape"))?;
        if !shape.eq((self.count,))? {
            return Err(PyValueError::new_err(format!(
                "actions have shape {shape}, but must have shape ({},): one for each row of the last \
                 step",
                self.count
            )));
        }
        let dtype = actions.getattr(intern!(py, "dtype"))?;
        let kind = dtype.getattr(intern!(py, "kind"))?;
        if !(kind.eq("i")? || kind.eq("u")?) {
            return Err(PyValueError::new_err(format!(
                "actions are {dtype}, but must be whole numbers"
            )));
        }
        let actions = actions.call_method1(intern!(py, "astype"), (intern!(py, "int64"),))?;
        PyBuffer::<i64>::get(&actions)?.to_vec(py)
    }

    fn illegal(py: Python<'_>, refusal: &Refusal) -> PyResult<PyErr> {
        let legal = words(py, &refusal.legal)?;
        let (row, seat) = (refusal.table, refusal.seat.index());
        let class = py
            .import("cardshark.errors")?
            .getattr("IllegalActionError")?;
        let error = class.call1((row, row, seat, refusal.action, &refusal.name, legal))?;
        Ok(PyErr::from_value(error))
    }
}

/// What `Tables.unfinished` gave, perhaps as it came back from a file. No text
/// here shows an action.
fn read_unfinished(saved: &Bound<'_, PyAny>, tables: usize) -> PyResult<Vec<Unfinished>> {
    let read = || {
        let format: u64 = saved.get_item("format")?.extract()?;
        if format != UNFINISHED_FORMAT {
            let text = format!("it has format {format}, not {UNFINISHED_FORMAT}");
            return Err(PyValueError::new_err(text));
        }
        let game: Vec<u64> = saved.get_item("game")?.extract()?;
        let actions: Vec<Vec<i64>> = saved.get_item("actions")?.extract()?;
        if saved.len()? != 3 || [game.len(), actions.len()] != [tables; 2] {
            let text = format!("it must have three fields, two of them with {tables} entries");
            return Err(PyValueError::new_err(text));
        }
        Ok(game.into_iter().zip(actions).collect())
    };
    read().map_err(|error| PyValueError::new_err(format!("unfinished cannot be read: {error}")))
}

/// Arrays in reference cycles count as held until this has run.
fn collect_garbage(py: Python<'_>) -> PyResult<()> {
    py.import("gc")?.call_method0("collect").map(drop)
}

fn megabytes(bytes: usize) -> usize {
    (bytes + 500_000) / 1_000_000
}

/// The number of each action by its word.
fn words<'py>(py: Python<'py>, legal: &[LegalAction]) -> PyResult<Bound<'py, PyDict>> {
    let legal = legal.iter().map(|action| (&action.name, action.number));
    legal.into_py_dict(py)
}

#[pymodule]
mod _native {
    #[pymodule_export]
    use super::spec::{describe, games};

    #[pymodule_export]
    use super::solver::{algorithms, evaluate, solve, tree};

    #[pymodule_export]
    use super::situation::situations;

    #[pymodule_export]
    const MAX_NODES: usize = super::solver::MAX_NODES;

    #[pymodule_export]
    use super::Tables;

    #[pymodule_export]
    #[expect(non_upper_case_globals, reason = "Python's name for it")]
    const __version__: &str = env!("CARGO_PKG_VERSION");
}
