//! What a seat sees depends on nothing that is hidden from it, in every state
//! of Kuhn and Leduc.

use std::collections::HashMap;

use cardshark_core::cards::Deck;
use cardshark_core::game::*;
use cardshark_core::variant::Schema;
use cardshark_core::view::{CardsSeen, Event, EventKind, Knowledge, SeatView, ViewWriter, Viewer};
use cardshark_games::small_poker::{kuhn, leduc, SmallPoker, State};

use super::{game, numbers, play, three, view, walk, Step};

/// In the games for two.
const STOCK: usize = 2;
const BOARD: usize = 3;

/// All that happened, as the viewer may know it, worked out from the actions
/// alone: each seat gets a card, and one more may lie open. At the end, whoever
/// has not folded (action 0) shows the card, unless only one seat is left.
pub fn known(viewer: Viewer, path: &[Step], end: bool, seats: usize) -> Vec<Option<Step>> {
    let folded = |seat| path.contains(&(Actor::Seat(Seat::new(seat)), Action::new(0)));
    let left = (0..seats).filter(|&seat| !folded(seat)).count();
    let mut known: Vec<_> = path.iter().copied().map(Some).collect();
    for (seat, card) in known.iter_mut().take(seats).enumerate() {
        let shows = end && left > 1 && !folded(seat);
        if !shows && viewer != Viewer::Seat(Seat::new(seat)) {
            *card = None;
        }
    }
    known
}

/// Over all states: two states in which a viewer knows the same give it equal
/// views, keys and masks, and two in which it knows something else give other
/// keys. The mask holds what the rules accept. Returns the number of different
/// situations.
///
/// The state never holds the open card before chance deals it, so that card
/// cannot differ between two states.
fn nothing_hidden_shows<G: Game>(game: &G) -> Result<usize, String> {
    let mut situations = HashMap::new();
    let mut keys = HashMap::new();
    let mut result = Ok(());
    let mut check = |state: &G::State, path: &[Step]| {
        let end = game.node(state) == Node::Terminal;
        let seats = (0..game.seats()).map(|seat| Viewer::Seat(Seat::new(seat)));
        for viewer in seats.chain([Viewer::Public]) {
            let seen = view(game, state, viewer);
            let mut mask = Mask::new();
            legal_actions(game, &seen, &mut mask);
            if let Viewer::Seat(seat) = viewer {
                for action in (0..game.action_count()).map(Action::new) {
                    let accepted = game.apply(&mut state.clone(), Actor::Seat(seat), action);
                    if accepted.is_ok() != mask.contains(action) {
                        return Err(format!("{viewer:?} has a wrong mask in {state:?}"));
                    }
                }
            }
            let (key, knows) = (
                seen.knowledge().key(),
                known(viewer, path, end, game.seats()),
            );
            let situation = (viewer, knows);
            if *keys.entry(key.clone()).or_insert(situation.clone()) != situation {
                return Err(format!("{viewer:?}: one key for two situations, {state:?}"));
            }
            let shown = (seen, key, mask);
            if *situations.entry(situation).or_insert(shown.clone()) != shown {
                return Err(format!("{viewer:?} sees something hidden in {state:?}"));
            }
        }
        Ok(())
    };
    let mut start = game.start(&[]).unwrap();
    walk(game, &mut start, &mut vec![], &mut |state, path| {
        if result.is_ok() {
            result = check(state, path);
        }
    });
    result.map(|()| situations.len())
}

#[test]
fn no_view_key_or_mask_depends_on_a_hidden_card() {
    for game in [game(kuhn()), game(leduc()), three()] {
        let situations = nothing_hidden_shows(&game).unwrap();
        println!("{}: {situations} situations", game.deck().id());
    }
}

/// Everything a view shows, in words. `?` is a hidden card.
fn in_words(game: &SmallPoker, deal: &str, viewer: Viewer) -> [String; 3] {
    let seen = view(game, &play(game, deal), viewer);
    let cards = |cards: CardsSeen<'_>| {
        let codes = cards
            .shown
            .iter()
            .map(|&card| game.deck().label(card).code());
        let codes: Vec<_> = codes.chain(vec!["?"; cards.hidden]).collect();
        codes.join(" ")
    };
    let event = |event: Event<'_>| match (event.head.decided_by, event.head.action) {
        (Some(seat), Some(action)) => {
            let mut name = String::new();
            game.action_name(Actor::Seat(seat), action, &mut name);
            format!("{} {name}", seat.index())
        }
        _ => {
            let place = event.head.to.or(event.head.from).unwrap();
            format!("{}={}", place.index(), cards(event.cards))
        }
    };
    let known = seen.knowledge();
    let places: Vec<_> = known.places().map(cards).collect();
    let events: Vec<_> = known.events().map(event).collect();
    [
        places.join("|"),
        events.join("|"),
        format!("{:?}", known.facts()),
    ]
}

#[test]
fn every_viewer_sees_what_it_should() {
    let game = game(leduc());
    let seats = [0, 1].map(|seat| Viewer::Seat(Seat::new(seat)));
    let late = "Kh Js check bet call Qs bet";
    let moves = "0 check|1 bet|0 call|3=Qs|0 bet";
    for (viewer, hands, dealt) in [
        (seats[0], "Kh|?", "0=Kh|1=?"),
        (seats[1], "?|Js", "0=?|1=Js"),
        (Viewer::Public, "?|?", "0=?|1=?"),
    ] {
        let expected = [
            format!("{hands}|? ? ?|Qs"),
            format!("{dealt}|{moves}"),
            "[7, 3, 1]".into(),
        ];
        assert_eq!(in_words(&game, late, viewer), expected);

        // A folded hand stays hidden.
        let mut folded = expected.clone();
        folded[1] += "|1 fold";
        folded[2] = "[7, 3, 0]".into();
        assert_eq!(in_words(&game, &format!("{late} fold"), viewer), folded);

        // At the showdown, everybody sees both hands.
        let shown = [
            "Kh|Js|? ? ?|Qs".into(),
            expected[1].clone() + "|1 call|0=Kh|1=Js",
            "[7, 7, 0]".into(),
        ];
        assert_eq!(in_words(&game, &format!("{late} call"), viewer), shown);
    }
}

/// Written by hand from the rules. The comparison of all states with each other
/// does not notice a number that is wrong in all of them.
#[test]
fn chips_and_moves_are_right_from_the_first_round_on() {
    let seats = [0, 1].map(|seat| Viewer::Seat(Seat::new(seat)));
    let public = Viewer::Public;
    let (kuhn, leduc) = (game(kuhn()), game(leduc()));
    for (game, deal, viewer, places, events, paid) in [
        // Kuhn: the ante is 1, and the bet of seat 1 adds 1.
        (
            &kuhn,
            "Q K check bet",
            seats[0],
            "Q|?|?",
            "0=Q|1=?|0 check|1 bet",
            "[1, 2, 0]",
        ),
        (
            &kuhn,
            "Q K check bet",
            seats[1],
            "?|K|?",
            "0=?|1=K|0 check|1 bet",
            "[1, 2, 0]",
        ),
        (
            &kuhn,
            "Q K check bet",
            public,
            "?|?|?",
            "0=?|1=?|0 check|1 bet",
            "[1, 2, 0]",
        ),
        // A call pays as much as the other seat, and both show their cards.
        (
            &kuhn,
            "Q K check bet call",
            seats[0],
            "Q|K|?",
            "0=Q|1=?|0 check|1 bet|0 call|0=Q|1=K",
            "[2, 2, 0]",
        ),
        (
            &kuhn,
            "Q K check bet call",
            seats[1],
            "Q|K|?",
            "0=?|1=K|0 check|1 bet|0 call|0=Q|1=K",
            "[2, 2, 0]",
        ),
        (
            &kuhn,
            "Q K check bet call",
            public,
            "Q|K|?",
            "0=?|1=?|0 check|1 bet|0 call|0=Q|1=K",
            "[2, 2, 0]",
        ),
        // Leduc, first round: the ante is 1, and the bet of seat 0 adds 2. No
        // card lies open yet.
        (
            &leduc,
            "Qh Ks bet",
            seats[0],
            "Qh|?|? ? ? ?|",
            "0=Qh|1=?|0 bet",
            "[3, 1, 1]",
        ),
        (
            &leduc,
            "Qh Ks bet",
            seats[1],
            "?|Ks|? ? ? ?|",
            "0=?|1=Ks|0 bet",
            "[3, 1, 1]",
        ),
        (
            &leduc,
            "Qh Ks bet",
            public,
            "?|?|? ? ? ?|",
            "0=?|1=?|0 bet",
            "[3, 1, 1]",
        ),
    ] {
        let expected = [places, events, paid];
        assert_eq!(in_words(game, deal, viewer), expected, "{deal}, {viewer:?}");
    }
}

/// Written by hand. Seat 2 folds the ace, and only the other two show.
#[test]
fn with_three_players_a_folded_card_stays_hidden_at_the_showdown() {
    let game = three();
    let seats = [0, 1, 2].map(|seat| Viewer::Seat(Seat::new(seat)));
    for (viewer, before, dealt, after) in [
        (seats[0], "Q|?|?|?", "0=Q|1=?|2=?", "Q|K|?|?"),
        (seats[1], "?|K|?|?", "0=?|1=K|2=?", "Q|K|?|?"),
        (seats[2], "?|?|A|?", "0=?|1=?|2=A", "Q|K|A|?"),
        (Viewer::Public, "?|?|?|?", "0=?|1=?|2=?", "Q|K|?|?"),
    ] {
        let moves = format!("{dealt}|0 check|1 bet|2 fold");
        let expected = [before.into(), moves.clone(), "[1, 2, 1, 0]".into()];
        assert_eq!(in_words(&game, "Q K A check bet fold", viewer), expected);
        let called = [
            after.into(),
            moves.clone() + "|0 call|0=Q|1=K",
            "[2, 2, 1, 0]".into(),
        ];
        assert_eq!(in_words(&game, "Q K A check bet fold call", viewer), called);
        // If seat 0 folds as well, nobody shows.
        let won = [before.into(), moves + "|0 fold", "[1, 2, 1, 0]".into()];
        assert_eq!(in_words(&game, "Q K A check bet fold fold", viewer), won);
    }
}

enum Fault {
    None,
    /// Adds a number that is made from the state to the size of the stock.
    Leak(fn(&SmallPoker, &State) -> usize),
    /// The open card lies on the table, but no event reports it.
    BoardNotReported,
}

/// The real game with a fault in its view. It copies the view of the real one.
struct Spoiled {
    real: SmallPoker,
    fault: Fault,
}

impl Spoiled {
    fn new(schema: &Schema, fault: Fault) -> Spoiled {
        let real = game(schema);
        Spoiled { real, fault }
    }
}

impl Game for Spoiled {
    type State = State;
    type Undo = State;

    fn deck(&self) -> &Deck {
        self.real.deck()
    }
    fn seats(&self) -> usize {
        self.real.seats()
    }
    fn action_count(&self) -> usize {
        self.real.action_count()
    }
    fn names(&self) -> &Names {
        self.real.names()
    }
    fn start(&self, carried: &[i64]) -> Result<State, CarriedInError> {
        self.real.start(carried)
    }
    fn node(&self, state: &State) -> Node {
        self.real.node(state)
    }
    fn outcomes(&self, state: &State, each: impl FnMut(Action, u32)) {
        self.real.outcomes(state, each);
    }
    fn apply(&self, state: &mut State, by: Actor, action: Action) -> Result<State, Illegal> {
        self.real.apply(state, by, action)
    }
    fn undo(&self, state: &mut State, undo: State) {
        self.real.undo(state, undo);
    }
    fn returns(&self, state: &State, out: &mut [i64]) {
        self.real.returns(state, out);
    }
    fn facts(&self, known: &Knowledge, out: &mut Vec<i64>) {
        self.real.facts(known, out);
    }
    fn mask(&self, view: &SeatView, out: &mut Mask) {
        self.real.mask(view, out);
    }
    fn action_name(&self, by: Actor, action: Action, out: &mut String) {
        self.real.action_name(by, action, out);
    }

    fn view(&self, state: &State, viewer: Viewer, out: &mut ViewWriter<'_>) {
        let real = view(&self.real, state, viewer);
        let known = real.knowledge();
        for (i, cards) in known.places().enumerate() {
            let more = match self.fault {
                Fault::Leak(leak) if i == STOCK => leak(&self.real, state),
                _ => 0,
            };
            let shown = cards.shown.iter().copied();
            out.place(Place::new(i), shown, cards.hidden + more);
        }
        for event in known.events() {
            let (shown, hidden) = (event.cards.shown.iter().copied(), event.cards.hidden);
            match (event.head.kind, event.head.to) {
                (EventKind::Dealt, Some(to)) => {
                    let forgotten = matches!(self.fault, Fault::BoardNotReported);
                    if !(forgotten && to.index() == BOARD) {
                        out.dealt(to, shown, hidden);
                    }
                }
                _ => out.event(event.head, shown, hidden),
            }
        }
    }
}

/// The rank of the card in a place, as its owner sees it.
fn rank(game: &SmallPoker, state: &State, place: usize) -> Option<usize> {
    let seen = view(game, state, Viewer::Seat(Seat::new(1)));
    let card = *seen.knowledge().place(Place::new(place)).shown.first()?;
    let rank = game.deck().attribute_named("rank")?;
    Some(game.deck().value(card, rank)?.index())
}

#[test]
fn a_planted_leak_is_found() {
    let hand: fn(&SmallPoker, &State) -> usize =
        |game, state| rank(game, state, 1).map_or(0, |rank| rank + 1);
    let pair: fn(&SmallPoker, &State) -> usize = |game, state| {
        let board = rank(game, state, BOARD);
        usize::from(board.is_some() && board == rank(game, state, 1))
    };
    for (schema, leak) in [(kuhn(), hand), (leduc(), hand), (leduc(), pair)] {
        // Without a fault, the copy is as good as the real game.
        let copy = Spoiled::new(schema, Fault::None);
        assert_eq!(
            nothing_hidden_shows(&copy),
            nothing_hidden_shows(&game(schema))
        );
        let found = nothing_hidden_shows(&Spoiled::new(schema, Fault::Leak(leak)));
        let found = found.unwrap_err();
        assert!(found.contains("sees something hidden"), "{found}");
    }
}

#[test]
fn an_open_card_that_no_event_reports_is_found() {
    let game = Spoiled::new(leduc(), Fault::BoardNotReported);
    let found = nothing_hidden_shows(&game).unwrap_err();
    assert!(found.contains("one key for two situations"), "{found}");
    // The checks for every game find it too. They do not know how many keys
    // there should be.
    let choose = &mut numbers(2);
    let found = (0..100).find_map(|_| check::key_holds_everything(&game, &[], choose).err());
    let found = found.unwrap().to_string();
    assert!(
        found.contains("sees a change that no event reports"),
        "{found}"
    );
    assert!(check::all(&game, &[], 100, choose).is_err());
}
