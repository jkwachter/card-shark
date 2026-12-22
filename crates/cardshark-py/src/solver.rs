//! Exact evaluation and tabular solvers on the whole tree of a game. Python
//! checks the arguments, writes most texts and keeps each tree; this side
//! builds it and runs everything long without the GIL.
//! Each call that does so has a row in the Python test named at it; a new
//! one needs a row too.

use std::time::{Duration, Instant};

use cardshark_algos::best_response::{self as exact, Evaluation, EvaluationError};
use cardshark_algos::cfr::Solver;
use cardshark_algos::policy::{Algorithm, TabularPolicy};
use cardshark_core::game::Seat;
use cardshark_core::tree::{TreeError, TreeHandle};
use pyo3::buffer::PyBuffer;
use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;
use pyo3::types::{PyBytes, PyDict};

use crate::spec::choose;

/// The most nodes a tree may have. Leduc has 9,457; a test shows the margin.
pub const MAX_NODES: usize = 1_000_000;

/// The algorithms that run, in the order that texts name them.
const RUNNING: [Algorithm; 4] = [
    Algorithm::CfrPlus,
    Algorithm::Dcfr,
    Algorithm::PcfrPlus,
    Algorithm::HsDcfr30,
];

/// How long a solve runs before Python may handle a signal such as Ctrl-C.
const SIGNALS: Duration = Duration::from_millis(100);

/// The iterations between two checks against the target.
const CHECK: u64 = 100;

/// One figure without the maker of the policy, which Python knows: value,
/// unit, measure, seat, exact.
type Figure = (f64, &'static str, &'static str, Option<usize>, bool);

/// The tree, the keys, which actions are legal, and the number of nodes.
type Built<'py> = (Tree, Vec<Bound<'py, PyBytes>>, Bound<'py, PyBytes>, usize);

/// The whole tree of one variant.
#[pyclass(frozen)]
pub struct Tree(TreeHandle);

/// The names of the algorithms that run, and of all that are known.
#[pyfunction]
pub fn algorithms() -> (Vec<&'static str>, Vec<&'static str>) {
    let names = |list: &[Algorithm]| list.iter().map(|a| a.as_str()).collect();
    (names(&RUNNING), names(&Algorithm::ALL))
}

/// The tree, built without the GIL; the keys of its information states in
/// ascending order; which actions are legal at each, one byte per action, row
/// by row; and the number of nodes. `name` is the game as texts write it;
/// `max_nodes` is for tests.
#[pyfunction]
#[pyo3(signature = (game_id, options, name, max_nodes=MAX_NODES))]
pub fn tree<'py>(
    py: Python<'py>,
    game_id: &str,
    options: &Bound<'py, PyDict>,
    name: &str,
    max_nodes: usize,
) -> PyResult<Built<'py>> {
    let (_, variant) = choose(game_id, options)?;
    // Guarded by test_each_long_call_lets_other_threads_run in python/tests/test_solver.py.
    let built = py.detach(|| cardshark_games::tree(&variant, max_nodes));
    let tree = built.map_err(|error| match error {
        TreeError::TooLarge { max_nodes } => PyValueError::new_err(format!(
            "the game tree of {name} has more than {} nodes. Exact solving works only on small games: use a smaller variant",
            thousands(max_nodes)
        )),
        error => refuse(error),
    })?;
    let (states, width) = (
        u32::try_from(tree.info_state_count()).expect("below the node limit"),
        tree.action_count(),
    );
    let keys: Vec<_> = (0..states)
        .map(|i| PyBytes::new(py, tree.info_state_key(i)))
        .collect();
    let mut legal = vec![0; states as usize * width];
    for i in 0..states {
        for action in tree.info_state_actions(i) {
            legal[i as usize * width + action.index()] = 1;
        }
    }
    let nodes = tree.node_count();
    Ok((Tree(tree), keys, PyBytes::new(py, &legal), nodes))
}

/// Figures about the policy with these rows in key order: `"values"` gives one
/// per seat; `"best_response"` the response value, policy value and gain of
/// `seat`; `"nash_conv"` one.
#[pyfunction]
pub fn evaluate(
    py: Python<'_>,
    tree: &Bound<'_, Tree>,
    probs: PyBuffer<f64>,
    what: &str,
    seat: usize,
) -> PyResult<Vec<Figure>> {
    let tree = &tree.get().0;
    let policy = TabularPolicy::new(tree, probs.to_vec(py)?).map_err(refuse)?;
    let figure = |e: Evaluation| -> Figure {
        let seat = e.seat.map(Seat::index);
        (e.value, e.unit.as_str(), e.measure.as_str(), seat, e.exact)
    };
    // Guarded by test_each_long_call_lets_other_threads_run in python/tests/test_solver.py.
    let found = py.detach(|| figures(tree, &policy, what, seat));
    Ok(found.map_err(refuse)?.into_iter().map(figure).collect())
}

fn figures(
    tree: &TreeHandle,
    policy: &TabularPolicy,
    what: &str,
    seat: usize,
) -> Result<Vec<Evaluation>, EvaluationError> {
    Ok(match what {
        "values" => exact::policy_values(tree, policy)?,
        "best_response" => {
            let found = exact::best_response(tree, policy, Seat::new(seat))?;
            vec![found.response_value, found.policy_value, found.gain]
        }
        "nash_conv" => vec![exact::nash_conv(tree, policy)?],
        _ => unreachable!("Python asks for nothing else"),
    })
}

/// Runs `algorithm` for `iterations` iterations, or until a check finds the
/// exploitability at most `target`. Returns the rows of the average policy in
/// key order, as native f64, and the iterations that ran. Other threads run
/// meanwhile, and signal handlers at least every 100 ms.
#[pyfunction]
pub fn solve<'py>(
    py: Python<'py>,
    tree: &Bound<'py, Tree>,
    algorithm: &str,
    iterations: u64,
    target: Option<f64>,
) -> PyResult<(Bound<'py, PyBytes>, u64)> {
    let tree = &tree.get().0;
    let runs = |known: &Algorithm| known.as_str() == algorithm;
    let algorithm = RUNNING.into_iter().find(runs).expect("one that runs");
    let mut solver = Solver::new(tree, algorithm, iterations);
    let reached = |solver: &Solver<'_>| {
        let average = solver.average_policy();
        let found = target.map(|t| exact::exploitability(tree, &average).map(|e| e.value <= t));
        found.is_some_and(|found| found.expect("Python passes target for two seats only"))
    };
    let mut stop = false;
    while !stop {
        // Guarded by test_each_long_call_lets_other_threads_run in python/tests/test_solver.py.
        stop = py.detach(|| {
            let start = Instant::now();
            loop {
                solver.iterate();
                let done = solver.done();
                if done == iterations || done % CHECK == 0 && reached(&solver) {
                    return true;
                }
                if start.elapsed() >= SIGNALS {
                    return false;
                }
            }
        });
        py.check_signals()?;
    }
    let average = solver.average_policy();
    let probs = average.probs().iter().flat_map(|p| p.to_ne_bytes());
    Ok((PyBytes::new(py, &probs.collect::<Vec<_>>()), solver.done()))
}

fn thousands(number: usize) -> String {
    let (mut text, len) = (number.to_string(), number.to_string().len());
    for at in (1..len).rev().filter(|at| (len - at) % 3 == 0) {
        text.insert(at, ',');
    }
    text
}

fn refuse(error: impl ToString) -> PyErr {
    PyValueError::new_err(error.to_string())
}
