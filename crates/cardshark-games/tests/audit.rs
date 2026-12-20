//! Faults in the core that no other test noticed, each closed by the smallest
//! test that does. They were found by changing the core in one small place at a
//! time and running every test.
//!
//! Most of them were in the general checks of `game::check`. Every later game
//! relies on those, so a check that no longer looks is worse than none.

use cardshark_core::cards::{CardType, Deck, Label};
use cardshark_core::game::*;
use cardshark_core::view::{EventHead, EventKind, SeatView, ViewWriter, Viewer};

/// A game made to be broken. Six cards: two for each seat, dealt in turn, one
/// laid open, one left over. Then seat 0 must take action 1; then both seats
/// choose action 1 or 2 at the same time; then it is over.
struct Broken {
    deck: Deck,
    names: Names,
    fault: Fault,
}

/// What is wrong with it.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Fault {
    Nothing,
    CarriedInNotShown,
    StockNeverShrinks,
    OrderShownToSpectator,
    HandDealtInSilence,
    HandShownToOther,
    WeightOfTwo,
    ReturnsAddUp,
    /// The open card is reported, but seat 1 sees only its back on the table.
    OpenCardFaceDown,
    /// Seat 1 is told of one card too many that was dealt to seat 0.
    OneCardTooMany,
    /// The rules also accept this from chance, or from a seat after the first
    /// move.
    ChanceMay(usize),
    SeatMay(usize, usize),
    /// Writes the places in the wrong order.
    PlacesSwapped,
}
use Fault::*;

const TYPES: usize = 6;
const STOCK: usize = 2;
const TABLE: usize = 3;
const OPENED: EventKind = EventKind::Named(0);
const END: EventKind = EventKind::Named(1);

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct State {
    carried: i64,
    /// For the seats in turn, then the open card.
    dealt: [Option<CardType>; 5],
    opened: bool,
    chosen: [Option<usize>; 2],
}

impl State {
    fn count(&self) -> usize {
        self.dealt.iter().flatten().count()
    }
}

impl Broken {
    fn new(fault: Fault) -> Broken {
        let mut deck = Deck::builder("six", 1);
        for i in 0..TYPES {
            let text = format!("c{i}");
            deck.card(Label::new(&text, &text, &text), 1, &[]);
        }
        let names = |names: &[&str]| names.iter().map(|&name| name.to_owned()).collect();
        Broken {
            deck: deck.build().unwrap(),
            names: Names {
                places: names(&["hand 0", "hand 1", "stock", "table"]),
                events: names(&["opened", "both chose"]),
                facts: vec![],
                carried_in: names(&["score"]),
            },
            fault,
        }
    }
}

impl Game for Broken {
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
            ..State::default()
        })
    }
    fn node(&self, state: &State) -> Node {
        let owing = |&seat: &usize| state.chosen[seat].is_none();
        let owing: SeatSet = (0..2).filter(owing).map(Seat::new).collect();
        if state.count() < 5 {
            Node::Chance
        } else if !state.opened {
            Node::Decision(Seat::new(0).into())
        } else if owing.is_empty() {
            Node::Terminal
        } else {
            Node::Decision(owing)
        }
    }
    fn outcomes(&self, state: &State, mut each: impl FnMut(Action, u32)) {
        let weight = if self.fault == WeightOfTwo { 2 } else { 1 };
        let left = |card: &CardType| !state.dealt.contains(&Some(*card));
        let left = self.deck.card_types().filter(left);
        left.for_each(|card| each(Action::card(card), weight));
    }
    fn apply(&self, state: &mut State, by: Actor, action: Action) -> Result<State, Illegal> {
        let (before, i) = (*state, action.index());
        match (by, self.node(state)) {
            (Actor::Chance, Node::Chance) => {
                let card = self.deck.card_type(i);
                let left = card.is_some() && !state.dealt.contains(&card);
                if left || self.fault == ChanceMay(i) {
                    let first = self.deck.card_type(0);
                    state.dealt[state.count()] = card.or(first);
                    return Ok(before);
                }
            }
            (Actor::Seat(_), Node::Decision(_)) if !state.opened => {
                if by == Actor::Seat(Seat::new(0)) && i == 1 {
                    state.opened = true;
                    return Ok(before);
                }
            }
            (Actor::Seat(seat), Node::Decision(owing)) => {
                let legal = owing.contains(seat) && [1, 2].contains(&i);
                if legal || self.fault == SeatMay(seat.index(), i) {
                    state.chosen[seat.index() % 2] = Some(i);
                    return Ok(before);
                }
            }
            _ => {}
        }
        Err(Illegal { by, action })
    }
    fn undo(&self, state: &mut State, undo: State) {
        *state = undo;
    }
    fn returns(&self, _: &State, out: &mut [i64]) {
        let keep = self.fault == ReturnsAddUp;
        out.iter_mut().for_each(|out| *out *= i64::from(keep));
    }
    fn view(&self, state: &State, viewer: Viewer, out: &mut ViewWriter<'_>) {
        let seat_1 = viewer == Viewer::Seat(Seat::new(1));
        // An unknown seat has no hand, so asking for its view is a mistake.
        if let Viewer::Seat(seat) = viewer {
            let _ = state.chosen[seat.index()];
        }
        let known = self.fault != CarriedInNotShown;
        out.carried_in(&[if known { state.carried } else { 0 }]);
        let sees = |seat| {
            let other = self.fault == HandShownToOther && seat_1;
            viewer == Viewer::Seat(Seat::new(seat)) || other
        };
        let hand = |seat: usize| state.dealt[..4].iter().skip(seat).step_by(2).flatten();
        let shown = |seat| hand(seat).copied().filter(move |_| sees(seat));
        let hidden = |seat| hand(seat).filter(|_| !sees(seat)).count();

        let places = if self.fault == PlacesSwapped {
            [1, 0]
        } else {
            [0, 1]
        };
        for seat in places {
            out.place(Place::new(seat), shown(seat), hidden(seat));
        }
        let gone = if self.fault == StockNeverShrinks {
            0
        } else {
            state.count()
        };
        out.place(Place::new(STOCK), [], TYPES - gone);
        let table = state.dealt[4];
        let face_up = table.filter(|_| !(seat_1 && self.fault == OpenCardFaceDown));
        let face_down = usize::from(table != face_up);
        out.place(Place::new(TABLE), face_up, face_down);

        for (i, card) in state.dealt[..4].iter().flatten().enumerate() {
            let seat = i % 2;
            let extra = usize::from(seat_1 && i == 0 && self.fault == OneCardTooMany);
            let back = usize::from(!sees(seat)) + extra;
            if seat == 1 || self.fault != HandDealtInSilence {
                out.dealt(Place::new(seat), sees(seat).then_some(*card), back);
            }
        }
        // A deal of no cards is no event.
        out.dealt(Place::new(TABLE), table, 0);
        if viewer == Viewer::Public && self.fault == OrderShownToSpectator {
            let order = usize::from(state.dealt[0] > state.dealt[2]);
            out.event(EventHead::new(END), [], order);
        }
        if state.opened {
            let by_seat_0 = EventHead {
                decided_by: Some(Seat::new(0)),
                action: Some(Action::new(1)),
                ..EventHead::new(OPENED)
            };
            out.event(by_seat_0, [], 0);
        }
        if self.node(state) == Node::Terminal {
            out.event(EventHead::new(END), [], 0);
        }
    }
    fn mask(&self, view: &SeatView, out: &mut Mask) {
        out.insert(Action::new(1));
        if view
            .knowledge()
            .events()
            .any(|event| event.head.kind == OPENED)
        {
            out.insert(Action::new(2));
        }
    }
    /// # Panics
    /// If a seat has no such action.
    fn action_name(&self, by: Actor, action: Action, out: &mut String) {
        out.push_str(match by {
            Actor::Seat(_) => ["nothing", "low", "high"][action.index()],
            Actor::Chance => "a card",
        });
    }
}

/// The same choice every time: the first or the last of what is possible.
fn always(last: bool) -> impl FnMut(usize) -> usize {
    move |n| if last { n - 1 } else { 0 }
}

/// Every mistake is there in every game, and one game is played. So each line
/// shows that `all` runs the check, and that the check still looks.
#[test]
fn one_game_is_enough_to_find_each_mistake() {
    let sound = Broken::new(Nothing);
    for last in [false, true] {
        assert_eq!(check::all(&sound, &[7], 1, &mut always(last)), Ok(()));
    }
    let refused = "but the view does not say so";
    for (fault, last, message) in [
        (CarriedInNotShown, false, "but the deal started from"),
        (StockNeverShrinks, false, "cards lie in all places"),
        (
            OrderShownToSpectator,
            false,
            "Public can tell in which order",
        ),
        (HandDealtInSilence, false, "that no event reports: hand 0"),
        (HandShownToOther, false, "dealt to somebody else"),
        (WeightOfTwo, false, "but these cards are left"),
        (ReturnsAddUp, false, "what the list held before"),
        (
            OpenCardFaceDown,
            false,
            "\"c4\" is shown to a spectator, but not to this",
        ),
        (OneCardTooMany, false, "cards dealt, a spectator"),
        // Chance deals the first card again, the last one, and one that the
        // deck does not have.
        (ChanceMay(0), false, refused),
        (ChanceMay(TYPES - 1), true, refused),
        (ChanceMay(TYPES), false, refused),
        // The first and the second seat take an action that they do not have,
        // and a third one joins in.
        (SeatMay(0, 3), false, refused),
        (SeatMay(1, 0), false, refused),
        (SeatMay(2, 1), false, refused),
    ] {
        let found = check::all(&Broken::new(fault), &[7], 1, &mut always(last));
        let found = found.map_or_else(|found| found.to_string(), |()| "nothing".into());
        assert!(
            found.contains(message),
            "{fault:?} was reported as: {found}"
        );
    }
}

/// Otherwise a card would be shown as lying in another hand.
#[test]
#[should_panic(expected = "places come in order")]
fn places_in_the_wrong_order_stop_the_view() {
    let game = Broken::new(PlacesSwapped);
    SeatView::new().fill(&game, &game.start(&[0]).unwrap(), Viewer::Public);
}

#[test]
fn a_deal_of_no_cards_is_no_event() {
    let (game, mut view) = (Broken::new(Nothing), SeatView::new());
    view.fill(&game, &game.start(&[0]).unwrap(), Viewer::Public);
    assert_eq!(view.knowledge().events().len(), 0);
}

/// A client can send any number. The rules must answer, not stop the program.
#[test]
fn an_unknown_seat_or_action_is_refused_in_words() {
    let game = Broken::new(Nothing);
    let mut state = game.start(&[0]).unwrap();
    let refused = |state: &mut State, by, action| {
        let error = apply_checked(&game, state, by, Action::new(action));
        error.expect_err("this must not be possible").legal.len()
    };
    let seat = |seat| Actor::Seat(Seat::new(seat));
    assert_eq!(refused(&mut state, Actor::Chance, 99), TYPES);
    for card in 0..5 {
        let dealt = game.apply(&mut state, Actor::Chance, Action::new(card));
        assert!(dealt.is_ok());
    }
    assert_eq!(refused(&mut state, seat(0), 3), 1);
    assert_eq!(refused(&mut state, seat(2), 1), 0);
    assert_eq!(refused(&mut state, Actor::Chance, 5), 0);
}

/// Who is asked first decides the order of moves in a record.
#[test]
fn of_several_seats_the_lowest_is_asked_first() {
    let first = |_: &SeatView, mask: &Mask| mask.iter().next().unwrap();
    let number = GameNumber::default();
    let game = play(&Broken::new(Nothing), &[0], number, |_| 0, first).unwrap();
    let by: Vec<_> = game.moves[5..].iter().map(|step| step.by).collect();
    assert_eq!(by, [0, 0, 1].map(|seat| Actor::Seat(Seat::new(seat))));
}

/// A mask is stored in words of 64 bits.
#[test]
fn a_mask_ends_where_the_actions_end() {
    for len in [1, 63, 64, 65, 128, 129] {
        let mut mask = Mask::new();
        mask.reset(len);
        mask.insert(Action::new(len - 1));
        assert!(mask.contains(Action::new(len - 1)));
        assert!(!mask.contains(Action::new(len)));
        let beyond = std::panic::catch_unwind(move || mask.insert(Action::new(len)));
        assert!(beyond.is_err(), "{len}");
    }
}
