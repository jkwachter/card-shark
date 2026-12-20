//! What Python is told about a game before it is played. All of it comes from
//! the registry, so a new game needs no line here.

use cardshark_core::game::{Game, GameVisitor};
use cardshark_core::variant::{Allowed, Payoff, Value, Variant};
use cardshark_core::view::{Encoder, Field, KEY_VERSION};
use cardshark_games::{find, registry, visit_game, RegisteredGame};
use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;
use pyo3::types::{PyBool, PyDict, PyList, PyTuple};

use crate::columns::{facts, Facts};

/// The id of every game, with all its options and their defaults.
#[pyfunction]
pub fn games(py: Python<'_>) -> PyResult<Bound<'_, PyDict>> {
    let games = PyDict::new(py);
    for game in registry() {
        games.set_item(game.id(), values(py, &game.schema().default_variant())?)?;
    }
    Ok(games)
}

/// What is played with these options. The names and the nesting are those of
/// `GameSpec.to_dict()`, and all of it is plain data.
#[pyfunction]
pub fn describe<'py>(
    py: Python<'py>,
    game_id: &str,
    options: &Bound<'py, PyDict>,
) -> PyResult<Bound<'py, PyDict>> {
    let (game, variant) = choose(game_id, options)?;
    let (metadata, shown) = (game.metadata(&variant), visit_game(&variant, Show));
    let bounds = metadata.return_bounds.iter();
    let bounds = bounds.map(|range| (*range.start(), *range.end()));

    let mut fields = Vec::new();
    for field in &shown.fields {
        let about = PyDict::new(py);
        about.set_item("name", &field.name)?;
        about.set_item("shape", PyTuple::new(py, &field.shape)?)?;
        about.set_item("about", &field.about)?;
        fields.push(about);
    }
    let observation = PyDict::new(py);
    observation.set_item("shape", PyTuple::new(py, &shown.shape)?)?;
    observation.set_item("version", shown.encoder_version)?;
    observation.set_item("fields", PyTuple::new(py, fields)?)?;

    let action = PyDict::new(py);
    action.set_item("num_actions", shown.facts.actions.len())?;
    action.set_item("version", metadata.action_version)?;
    action.set_item("names", PyTuple::new(py, &shown.facts.actions)?)?;

    let spec = PyDict::new(py);
    spec.set_item("game_id", game.id())?;
    spec.set_item("variant", values(py, &variant)?)?;
    spec.set_item("deck", metadata.deck)?;
    spec.set_item("num_seats", metadata.seats)?;
    spec.set_item("units_per_point", metadata.return_scale)?;
    spec.set_item(
        "return_bounds_units",
        PyTuple::new(py, bounds.collect::<Vec<_>>())?,
    )?;
    spec.set_item(
        "payoff",
        match metadata.payoff {
            Payoff::ZeroSum => "zero-sum",
            _ => unreachable!("every kind of payoff has a word here"),
        },
    )?;
    spec.set_item("observation_spec", observation)?;
    spec.set_item("action_spec", action)?;
    spec.set_item("info_state_key_version", KEY_VERSION)?;
    Ok(spec)
}

/// The game with this id, and its defaults with these options. All problems are
/// reported at once, in the words of the game.
pub fn choose(
    game_id: &str,
    options: &Bound<'_, PyDict>,
) -> PyResult<(&'static RegisteredGame, Variant)> {
    let refuse = |text: String| PyValueError::new_err(text);
    let game = find(game_id).map_err(|error| refuse(error.to_string()))?;
    let (mut given, mut unreadable) = (Vec::new(), Vec::new());
    for (name, value) in options {
        let name = name.str()?.to_string();
        let value = match read(&value) {
            Some(value) => value,
            // The game refuses a value of the wrong kind. Its text then gets what
            // the user wrote in place of this one.
            None => {
                let mut known = game.schema().definition().options.iter();
                let wrong = match known.find(|option| option.name == name).map(|o| &o.allowed) {
                    Some(Allowed::Numbers { .. }) => Value::Number(0),
                    _ => Value::Numbers(vec![]),
                };
                let is = |value: String| format!("option {name:?} is {value}, ");
                unreadable.push((is(wrong.to_string()), is(value.repr()?.to_string())));
                wrong
            }
        };
        given.push((name, value));
    }
    let given: Vec<_> = given.iter().map(|(n, v)| (n.as_str(), v.clone())).collect();
    let variant = game.schema().variant(&given).map_err(|mut error| {
        for problem in &mut error.problems {
            let rest = |(wrong, written): &(String, String)| {
                let rest = problem.strip_prefix(wrong.as_str())?;
                Some(format!("{written}{rest}"))
            };
            if let Some(text) = unreadable.iter().find_map(rest) {
                *problem = text;
            }
        }
        refuse(error.to_string())
    })?;
    Ok((game, variant))
}

/// A whole number, or a list or tuple of them. True and False are none, nor are
/// those of NumPy and PyTorch, although Python can use some of them as 1 and 0.
fn read(value: &Bound<'_, PyAny>) -> Option<Value> {
    let number = |value: &Bound<'_, PyAny>| {
        let dtype = value.getattr("dtype").map(|dtype| dtype.to_string());
        let is_truth = dtype.is_ok_and(|dtype| dtype.ends_with("bool"));
        if is_truth || value.is_instance_of::<PyBool>() {
            return None;
        }
        value.extract::<i64>().ok()
    };
    if let Some(number) = number(value) {
        return Some(Value::Number(number));
    }
    if !(value.is_instance_of::<PyList>() || value.is_instance_of::<PyTuple>()) {
        return None;
    }
    let numbers = value.try_iter().ok()?.map(|item| number(&item.ok()?));
    numbers.collect::<Option<_>>().map(Value::Numbers)
}

fn values<'py>(py: Python<'py>, variant: &Variant) -> PyResult<Bound<'py, PyDict>> {
    let options = PyDict::new(py);
    for (name, value) in variant.values() {
        match value {
            Value::Number(number) => options.set_item(name, number)?,
            Value::Numbers(list) => options.set_item(name, PyTuple::new(py, list)?)?,
            _ => unreachable!("every kind of value has a form in Python"),
        }
    }
    Ok(options)
}

/// What only the rules and the encoder know.
struct Shown {
    facts: Facts,
    shape: Vec<usize>,
    fields: Vec<Field>,
    encoder_version: u32,
}

struct Show;

impl GameVisitor for Show {
    type Out = Shown;

    fn visit<G: Game, E: Encoder<G> + 'static>(self, game: G, encoder: E) -> Shown {
        Shown {
            facts: facts(&game, &encoder),
            shape: encoder.shape().to_vec(),
            fields: encoder.fields().to_vec(),
            encoder_version: encoder.version(),
        }
    }
}
