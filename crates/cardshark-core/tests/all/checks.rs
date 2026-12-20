//! Faults that only show after the first move, in a game made for them. It
//! offers the same three actions in every turn, like insurance in blackjack:
//! nothing but the events says what a seat chose.

use cardshark_core::cards::{Deck, Label};
use cardshark_core::game::*;
use cardshark_core::view::{EventHead, EventKind, SeatView, ViewWriter, Viewer};

#[derive(Clone, Copy, Debug, PartialEq)]
enum Fault {
    Nothing,
    NumberChanges,
    /// The card lies face down until the first move. Then the old event shows it.
    OldDealTurnsUp,
    SecondMoveSilent,
    /// Only if it is "yes"; "no" and "perhaps" are reported. Seat 0 decides again
    /// at once, with the same actions.
    ThirdMoveYesSilent,
    /// The event comes, but does not tell the last two actions apart.
    FirstMoveUnnamed,
    /// By the spectator only.
    FirstMoveForgotten,
    MovesSwapped,
    /// Seat 0 decides again before its first move is reported.
    FirstMoveSecretTooLong,
    ErrorNamesSeat0,
    /// Whoever says perhaps moves the card to seat 1, and no event reports it.
    CardMovesUnseen,
    /// One more event after the last move, the same for everybody.
    EndsWith(EventHead),
}
use Fault::*;

/// Who says no, yes or perhaps, after one card is laid open before seat 0.
const TURNS: [usize; 4] = [0, 1, 0, 0];

struct YesOrNo {
    deck: Deck,
    names: Names,
    fault: Fault,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct State {
    carried: i64,
    dealt: bool,
    said: [usize; 4],
    moves: usize,
}

impl YesOrNo {
    fn new(fault: Fault) -> YesOrNo {
        let mut deck = Deck::builder("one", 1);
        deck.card(Label::new("c", "c", "c"), 1, &[]);
        let names = |names: &[&str]| names.iter().map(|&name| name.to_owned()).collect();
        YesOrNo {
            deck: deck.build().unwrap(),
            names: Names {
                places: names(&["hand 0", "hand 1", "stock"]),
                events: names(&["said"]),
                facts: vec![],
                carried_in: names(&["score"]),
            },
            fault,
        }
    }
}

impl Game for YesOrNo {
    type State = State;
    type Undo = State;

    fn deck(&self) -> &Deck {
        &self.deck
    }
    fn seats(&self) -> usize {
        2
    }
    fn action_count(&self) -> usize {
        3
    }
    fn names(&self) -> &Names {
        &self.names
    }
    fn start(&self, carried: &[i64]) -> Result<State, CarriedInError> {
        let &[carried] = carried else {
            return Err(CarriedInError("one score".into()));
        };
        Ok(State {
            carried,
            dealt: false,
            said: [0; 4],
            moves: 0,
        })
    }
    fn node(&self, state: &State) -> Node {
        match state.moves {
            _ if !state.dealt => Node::Chance,
            4 => Node::Terminal,
            moves => Node::Decision(Seat::new(TURNS[moves]).into()),
        }
    }
    fn outcomes(&self, _: &State, mut each: impl FnMut(Action, u32)) {
        each(Action::new(0), 1);
    }
    fn apply(&self, state: &mut State, by: Actor, action: Action) -> Result<State, Illegal> {
        let (before, index) = (*state, action.index());
        match (by, self.node(state)) {
            (Actor::Chance, Node::Chance) if index == 0 => state.dealt = true,
            (Actor::Seat(seat), Node::Decision(seats)) if seats.contains(seat) && index < 3 => {
                state.said[state.moves] = index;
                state.moves += 1;
            }
            (Actor::Seat(_), _) if self.fault == ErrorNamesSeat0 => {
                let by = Actor::Seat(Seat::new(0));
                return Err(Illegal { by, action });
            }
            _ => return Err(Illegal { by, action }),
        }
        Ok(before)
    }
    fn undo(&self, state: &mut State, undo: State) {
        *state = undo;
    }
    fn returns(&self, _: &State, out: &mut [i64]) {
        out.fill(0);
    }
    fn view(&self, state: &State, viewer: Viewer, out: &mut ViewWriter<'_>) {
        let changed = self.fault == NumberChanges && state.moves > 0;
        out.carried_in(&[if changed { 0 } else { state.carried }]);
        let face_down = self.fault == OldDealTurnsUp && state.dealt && state.moves == 0;
        let seen = state.dealt && !face_down;
        let card = self.deck.card_types().next().filter(|_| seen);
        let moves_card = |said: &usize| self.fault == CardMovesUnseen && *said == 2;
        let moved = state.said[..state.moves].iter().any(moves_card);
        let (stays, went) = (card.filter(|_| !moved), card.filter(|_| moved));
        out.place(Place::new(0), stays, usize::from(face_down));
        out.place(Place::new(1), went, 0);
        out.place(Place::new(2), [], usize::from(!state.dealt));
        out.dealt(Place::new(0), card, usize::from(face_down));
        let secret = self.fault == FirstMoveSecretTooLong && (1..3).contains(&state.moves);
        if secret && viewer == Viewer::Seat(Seat::new(0)) {
            out.committed(card);
        }
        for i in 0..state.moves {
            let swapped = self.fault == MovesSwapped && state.moves == 3 && i < 2;
            let i = if swapped { 1 - i } else { i };
            let is = |at, fault| i == at && self.fault == fault;
            let gone = viewer == Viewer::Public && state.moves > 1 && is(0, FirstMoveForgotten);
            let unsaid = is(2, ThirdMoveYesSilent) && state.said[i] == 1;
            let unsaid = unsaid || moves_card(&state.said[i]);
            if secret && i == 0 || is(1, SecondMoveSilent) || unsaid || gone {
                continue;
            }
            let named = !is(0, FirstMoveUnnamed) || state.said[i] == 0;
            let head = EventHead {
                decided_by: Some(Seat::new(TURNS[i])),
                action: named.then(|| Action::new(state.said[i])),
                ..EventHead::new(EventKind::Named(0))
            };
            out.event(head, [], 0);
        }
        if let (EndsWith(head), 4) = (self.fault, state.moves) {
            out.event(head, [], 0);
        }
    }
    fn mask(&self, _: &SeatView, out: &mut Mask) {
        (0..3).for_each(|action| out.insert(Action::new(action)));
    }
    fn action_name(&self, _: Actor, action: Action, out: &mut String) {
        out.push_str(["no", "yes", "perhaps"][action.index()]);
    }
}

#[test]
fn faults_after_the_first_move_are_found() {
    let check = |fault| check::all(&YesOrNo::new(fault), &[7], 1, &mut |n| n - 1);
    assert_eq!(check(Nothing), Ok(()));
    for (fault, message) in [
        (NumberChanges, "sees [0], but the deal started from [7]"),
        (OldDealTurnsUp, "Seat(Seat(0)) no longer sees Event"),
        (SecondMoveSilent, "Seat(Seat(1)) cannot tell from its key"),
        (ThirdMoveYesSilent, "its key that it chose Action(1)"),
        (FirstMoveUnnamed, "whether it chose Action(1) or Action(2)"),
        (
            FirstMoveSecretTooLong,
            "Seat(Seat(0)) cannot tell from its key",
        ),
        (FirstMoveForgotten, "Public no longer sees Event"),
        (MovesSwapped, "no longer sees Event"),
    ] {
        let text = check(fault).expect_err("a fault").to_string();
        assert!(text.contains(message), "{fault:?}: {text}");
    }
}

/// Each moment is compared with two that may follow. An unseen change is found
/// in the first of them alone, and in the second alone.
#[test]
fn both_moments_after_this_one_are_compared_with_it() {
    for unseen in [1, 2] {
        let mut choices = 0;
        let mut choose = |n| {
            choices += usize::from(n == 3);
            2 * usize::from(n == 3 && choices == unseen)
        };
        let game = YesOrNo::new(CardMovesUnseen);
        let found = check::key_holds_everything(&game, &[7], &mut choose);
        let text = found.expect_err("a fault").to_string();
        assert!(
            text.contains("no event reports: hand 0"),
            "{unseen}: {text}"
        );
    }
}

#[test]
fn events_that_nobody_can_name_are_found() {
    let check = |head| check::all(&YesOrNo::new(EndsWith(head)), &[7], 1, &mut |n| n - 1);
    let head = |kind, place, seat, action| EventHead {
        kind,
        from: Some(Place::new(place)),
        to: Some(Place::new(place)),
        decided_by: Some(Seat::new(seat)),
        action: Some(Action::new(action)),
    };
    let last = head(EventKind::Named(0), 2, 1, 2);
    assert_eq!(check(last), Ok(()));
    let (from, to) = (Some(Place::new(3)), Some(Place::new(3)));
    for (head, message) in [
        (head(EventKind::Named(1), 2, 1, 2), "only 1 kinds of event"),
        (EventHead { from, ..last }, "only 3 places"),
        (EventHead { to, ..last }, "only 3 places"),
        (head(EventKind::Named(0), 2, 2, 2), "only 2 seats"),
        (head(EventKind::Named(0), 2, 1, 3), "only 3 actions"),
    ] {
        let text = check(head).expect_err("a fault").to_string();
        assert!(text.contains(message), "{head:?}: {text}");
    }
}

/// Even a game with a wrong error does not tell a seat what another may do.
#[test]
fn a_refusal_speaks_only_of_the_seat_that_asked() {
    for fault in [Nothing, ErrorNamesSeat0] {
        let game = YesOrNo::new(fault);
        let mut state = game.start(&[7]).unwrap();
        let dealt = game.apply(&mut state, Actor::Chance, Action::new(0));
        assert!(dealt.is_ok());
        let asks = Actor::Seat(Seat::new(1));
        let refused = apply_checked(&game, &mut state, asks, Action::new(1)).unwrap_err();
        assert_eq!(
            refused.to_string(),
            "seat 1 may not choose \"yes\" now; it has nothing to decide"
        );
    }
}
