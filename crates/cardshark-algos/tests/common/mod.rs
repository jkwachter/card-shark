//! Test games shared by the test files of cardshark-algos.

use cardshark_core::cards::Deck;
use cardshark_core::game::*;
use cardshark_core::view::{Knowledge, SeatView, ViewWriter, Viewer};
use cardshark_games::small_poker::{SmallPoker, State};

/// Kuhn whose chance outcomes come in reverse order, the i-th with its weight
/// times i (the Auditor's `Reordered`, AUD-12): our three games weight every
/// outcome 1, so only here can 1 / (number of outcomes) differ from weight / total.
pub struct Weighted(pub SmallPoker);

impl Game for Weighted {
    type State = State;
    type Undo = State;
    fn deck(&self) -> &Deck {
        self.0.deck()
    }
    fn seats(&self) -> usize {
        self.0.seats()
    }
    fn action_count(&self) -> usize {
        self.0.action_count()
    }
    fn names(&self) -> &Names {
        self.0.names()
    }
    fn start(&self, carried: &[i64]) -> Result<State, CarriedInError> {
        self.0.start(carried)
    }
    fn node(&self, state: &State) -> Node {
        self.0.node(state)
    }
    fn outcomes(&self, state: &State, mut each: impl FnMut(Action, u32)) {
        let mut all = vec![];
        self.0
            .outcomes(state, |action, weight| all.push((action, weight)));
        for (i, (action, weight)) in (1..).zip(all.into_iter().rev()) {
            each(action, weight * i);
        }
    }
    fn apply(&self, state: &mut State, by: Actor, action: Action) -> Result<State, Illegal> {
        self.0.apply(state, by, action)
    }
    fn undo(&self, state: &mut State, undo: State) {
        self.0.undo(state, undo);
    }
    fn returns(&self, state: &State, out: &mut [i64]) {
        self.0.returns(state, out);
    }
    fn view(&self, state: &State, viewer: Viewer, out: &mut ViewWriter<'_>) {
        self.0.view(state, viewer, out);
    }
    fn facts(&self, known: &Knowledge, out: &mut Vec<i64>) {
        self.0.facts(known, out);
    }
    fn mask(&self, view: &SeatView, out: &mut Mask) {
        self.0.mask(view, out);
    }
    fn action_name(&self, by: Actor, action: Action, out: &mut String) {
        self.0.action_name(by, action, out);
    }
}
