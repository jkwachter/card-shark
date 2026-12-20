//! The engine for Python. It is not for users: the package `cardshark` wraps it.

mod columns;
mod spec;

use std::ffi::c_int;
use std::sync::{Mutex, TryLockError};

use cardshark_batch::{BatchError, LegalAction, Refusal};
use cardshark_core::rng::Origin;
use cardshark_games::visit_game;
use pyo3::buffer::PyBuffer;
use pyo3::exceptions::{PyMemoryError, PyRuntimeError, PyValueError};
use pyo3::types::{IntoPyDict, PyBytes, PyDict, PyString, PyTuple};
use pyo3::{ffi, intern, prelude::*};

use columns::{AnyTables, Memory, SetUp, SetUpError};
use spec::choose;

const BUSY: &str = "another thread is using this environment. Give each thread its own";
const BROKEN: &str = "an earlier call stopped halfway, so some tables have moved and others have \
                      not. Make a new environment";

/// The memory of one column, for as long as an array shows it.
#[pyclass(frozen)]
struct Column(Memory);

#[pymethods]
impl Column {
    // SAFETY: Python calls this with a view that it wants filled.
    unsafe fn __getbuffer__(
        slf: Bound<'_, Self>,
        view: *mut ffi::Py_buffer,
        flags: c_int,
    ) -> PyResult<()> {
        let memory = &slf.get().0;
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
    /// Locked only without the GIL. Otherwise one thread could hold the GIL and
    /// wait for the lock, and another hold the lock and wait for the GIL.
    tables: Mutex<Box<dyn AnyTables>>,
    count: usize,
    arrays: Vec<Array>,
    asarray: Py<PyAny>,
    frombuffer: Py<PyAny>,
}

#[pymethods]
impl Tables {
    /// One seed for all tables, or one for each. Whoever calls this has checked
    /// that there are tables, and that their numbers and seeds fit.
    #[new]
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
    ) -> PyResult<Self> {
        let (game, variant) = choose(game_id, options)?;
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
        Ok(Tables {
            count: tables as usize,
            arrays: facts.columns.iter().map(array).collect::<PyResult<_>>()?,
            asarray: numpy.getattr("asarray")?.unbind(),
            frombuffer: numpy.getattr("frombuffer")?.unbind(),
            tables: Mutex::new(made),
        })
    }

    /// The rows as they stand now: after the start, game 0 of every table.
    fn observe<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyDict>> {
        self.arrays(py, self.run(py, |tables| tables.observe())?)
    }

    /// Gives up the game at every table and deals the next one.
    fn deal_again<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyDict>> {
        self.arrays(py, self.run(py, |tables| tables.deal_again())?)
    }

    /// One action for each row. If one is not legal, nothing moves.
    fn step<'py>(
        &self,
        py: Python<'py>,
        actions: &Bound<'py, PyAny>,
    ) -> PyResult<Bound<'py, PyDict>> {
        let actions = self.whole_numbers(actions)?;
        self.arrays(py, self.run(py, |tables| tables.step(&actions))?)
    }

    /// A legal action for each row, each equally likely. The same seed gives the
    /// same ones.
    fn random_actions(&self, py: Python<'_>) -> PyResult<Vec<i64>> {
        let mut actions = vec![0; self.count];
        self.run(py, |tables| tables.random_actions(&mut actions))?;
        Ok(actions)
    }

    /// For each row, the key of what the deciding seat knows now.
    fn info_state_key<'py>(&self, py: Python<'py>) -> PyResult<Vec<Bound<'py, PyBytes>>> {
        let keys = self.run(py, |tables| tables.info_state_key())?;
        Ok(keys.iter().map(|key| PyBytes::new(py, key)).collect())
    }

    /// For each row, the number of each action that is legal now, by its word.
    fn legal_actions<'py>(&self, py: Python<'py>) -> PyResult<Vec<Bound<'py, PyDict>>> {
        let legal = self.run(py, |tables| tables.legal_actions())?;
        legal.iter().map(|legal| words(py, legal)).collect()
    }
}

impl Tables {
    /// Works on the tables while other Python threads go on.
    fn run<T: Send>(
        &self,
        py: Python<'_>,
        work: impl FnOnce(&mut dyn AnyTables) -> Result<T, BatchError> + Send,
    ) -> PyResult<T> {
        let done = py.detach(|| match self.tables.try_lock() {
            Ok(mut tables) => Some(work(&mut **tables)),
            Err(TryLockError::WouldBlock) => None,
            // The engine panicked while it held the lock.
            Err(TryLockError::Poisoned(_)) => Some(Err(BatchError::Broken)),
        });
        let text = match done {
            Some(Ok(result)) => return Ok(result),
            Some(Err(BatchError::Refused(refusal))) => return Err(Self::illegal(py, &refusal)?),
            Some(Err(BatchError::Broken)) => BROKEN.to_owned(),
            Some(Err(error)) => error.to_string(),
            None => BUSY.to_owned(),
        };
        Err(PyRuntimeError::new_err(text))
    }

    fn arrays<'py>(&self, py: Python<'py>, memory: Vec<Memory>) -> PyResult<Bound<'py, PyDict>> {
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
    use super::Tables;

    #[pymodule_export]
    #[expect(non_upper_case_globals, reason = "Python's name for it")]
    const __version__: &str = env!("CARGO_PKG_VERSION");
}
