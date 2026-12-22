//! Each information state in words, and as its seat observes it. Only the
//! deciding seat's view and the public view are read, never the state, so no
//! card that the seat cannot see gets in.

use std::collections::BTreeMap;

use cardshark_core::cards::CardType;
use cardshark_core::game::{legal_actions, Actor, Game, GameVisitor, Mask, Node, Seat};
use cardshark_core::view::{Encoder, SeatView, Viewer};
use cardshark_games::visit_game;
use pyo3::prelude::*;
use pyo3::types::{PyBytes, PyDict};

use crate::spec::choose;

/// The seat that decides, the codes of the cards it sees that are not shown to
/// every seat and of those that are, and what it has seen happen, in order:
/// `(Some(seat), word)` for an action, `(None, code)` for a shown card.
type Situation = (usize, Vec<String>, Vec<String>, Steps);
type Steps = Vec<(Option<usize>, String)>;

/// By key: the situation, and the observation as native f32.
type Found = BTreeMap<Vec<u8>, (Situation, Vec<u8>)>;

/// The situation of every information state where a seat decides, in key order,
/// and what that seat observes there, as native f32, one row after the other.
#[pyfunction]
pub fn situations<'py>(
    py: Python<'py>,
    game_id: &str,
    options: &Bound<'py, PyDict>,
) -> PyResult<(Vec<Situation>, Bound<'py, PyBytes>)> {
    let (_, variant) = choose(game_id, options)?;
    // Guarded by test_each_long_call_lets_other_threads_run in python/tests/test_solver.py.
    let found = py.detach(|| visit_game(&variant, Walk));
    let (situations, rows): (_, Vec<_>) = found.into_values().unzip();
    Ok((situations, PyBytes::new(py, &rows.concat())))
}

struct Walk;

impl GameVisitor for Walk {
    type Out = Found;

    fn visit<G: Game, E: Encoder<G> + 'static>(self, game: G, encoder: E) -> Self::Out {
        let mut found = BTreeMap::new();
        let mut state = game.start(&[]).expect("nothing is carried in");
        walk(&game, &encoder, &mut state, &mut found);
        found
    }
}

fn walk<G: Game>(game: &G, encoder: &impl Encoder<G>, state: &mut G::State, found: &mut Found) {
    let mut actions = Vec::new();
    let by = match game.node(state) {
        Node::Terminal => return,
        Node::Chance => {
            game.outcomes(state, |action, _| actions.push(action));
            Actor::Chance
        }
        Node::Decision(seats) => {
            let seat = seats.iter().next().expect("somebody decides");
            let (mut own, mut public, mut mask) = (SeatView::new(), SeatView::new(), Mask::new());
            own.fill(game, state, Viewer::Seat(seat));
            public.fill(game, state, Viewer::Public);
            legal_actions(game, &own, &mut mask);
            actions.extend(mask.iter());
            let made = || {
                let mut row = vec![0.0; encoder.shape().iter().product()];
                encoder.encode(game, own.knowledge(), &mut row);
                let row = row.iter().flat_map(|x| x.to_ne_bytes()).collect();
                (situation(game, seat, &own, &public), row)
            };
            found.entry(own.knowledge().key()).or_insert_with(made);
            Actor::Seat(seat)
        }
    };
    for action in actions {
        let Ok(undo) = game.apply(state, by, action) else {
            unreachable!("the game offered it")
        };
        walk(game, encoder, state, found);
        game.undo(state, undo);
    }
}

fn situation<G: Game>(game: &G, seat: Seat, own: &SeatView, public: &SeatView) -> Situation {
    let code = |card: &CardType| game.deck().label(*card).code().to_owned();
    let seen = |view: &SeatView| -> Vec<CardType> {
        let places = view.knowledge().places();
        places.flat_map(|cards| cards.shown.to_vec()).collect()
    };
    let shown = seen(public);
    let mut happened = Vec::new();
    for event in own.knowledge().events() {
        if let (Some(by), Some(action)) = (event.head.decided_by, event.head.action) {
            let mut word = String::new();
            game.action_name(Actor::Seat(by), action, &mut word);
            happened.push((Some(by.index()), word));
        } else {
            let cards = event.cards.shown.iter().filter(|card| shown.contains(card));
            happened.extend(cards.map(|card| (None, code(card))));
        }
    }
    let mut only_own = seen(own);
    for card in &shown {
        // Each shown card once: a deck may hold equal cards.
        if let Some(at) = only_own.iter().position(|c| c == card) {
            only_own.remove(at);
        }
    }
    let own = only_own.iter().map(code).collect();
    let shown = shown.iter().map(code).collect();
    (seat.index(), own, shown, happened)
}
