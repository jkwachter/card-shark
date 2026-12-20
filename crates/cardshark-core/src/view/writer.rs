use super::{Cards, EventKind, SeatView, Viewer};
use crate::cards::CardType;
use crate::game::{Action, Game, Node, Place, Seat, SeatSet};

/// What is known about an event apart from its cards. Leave out what does not
/// apply: `EventHead { to: Some(hand), ..EventHead::new(kind) }`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct EventHead {
    pub kind: EventKind,
    /// The seat that decided it.
    pub decided_by: Option<Seat>,
    pub from: Option<Place>,
    pub to: Option<Place>,
    /// The action, unless it is hidden from the viewer. With it, a deal can be
    /// played again from what a view shows.
    pub action: Option<Action>,
}

impl EventHead {
    pub fn new(kind: EventKind) -> EventHead {
        EventHead {
            kind,
            decided_by: None,
            from: None,
            to: None,
            action: None,
        }
    }
}

/// The only way to write into a [`SeatView`]. See [`Game::view`].
pub struct ViewWriter<'a> {
    view: &'a mut SeatView,
}

pub(super) fn fill<G: Game>(view: &mut SeatView, game: &G, state: &G::State, viewer: Viewer) {
    let (known, status) = (&mut view.knowledge, &mut view.status);
    // Not empty if the game panicked while it filled this view before.
    view.wave.clear();
    view.wave_hidden.clear();
    known.viewer = viewer;
    known.carried_in.clear();
    known.places.clear();
    known.place_cards.clear();
    known.events.clear();
    known.event_cards.clear();
    known.facts.clear();
    known.picks.clear();
    status.owing = match game.node(state) {
        Node::Decision(seats) => seats,
        Node::Chance | Node::Terminal => SeatSet::EMPTY,
    };
    status.plays_from.clear();
    let hand = |seat| (seat, game.plays_from(state, seat));
    status.plays_from.extend(status.owing.iter().map(hand));
    let owes = matches!(viewer, Viewer::Seat(seat) if status.owing.contains(seat));
    status.to_choose = usize::from(owes);
    status.committed.clear();

    let mut writer = ViewWriter { view };
    game.view(state, viewer, &mut writer);
    writer.next_wave();
    // The last deal must be an event before the game counts events.
    debug_assert!(view.wave.is_empty() && view.wave_hidden.is_empty());
    let mut facts = std::mem::take(&mut view.knowledge.facts);
    game.facts(&view.knowledge, &mut facts);
    view.knowledge.facts = facts;
    let (known, names) = (&view.knowledge, game.names());
    assert_eq!(known.places.len(), names.places.len(), "places in the view");
    assert_eq!(known.facts.len(), names.facts.len(), "facts in the view");
    assert_eq!(
        known.carried_in.len(),
        names.carried_in.len(),
        "carried-in numbers in the view"
    );
}

/// Adds cards to the end of a list, in canonical order.
fn append(
    list: &mut Vec<CardType>,
    cards: impl IntoIterator<Item = CardType>,
    hidden: usize,
) -> Cards {
    let from = list.len();
    list.extend(cards);
    list[from..].sort_unstable();
    Cards {
        from,
        to: list.len(),
        hidden,
    }
}

impl ViewWriter<'_> {
    /// The numbers that [`Game::start`] received, all of them and in order.
    pub fn carried_in(&mut self, values: &[i64]) {
        self.view.knowledge.carried_in.extend_from_slice(values);
    }

    /// What lies in a place now: the cards this viewer knows, and the number of
    /// those it does not. Once for every place, in the order of their numbers.
    ///
    /// It must follow from the events that this viewer saw, because the key is
    /// made from events and leaves the places out.
    ///
    /// # Panics
    /// If it is another place's turn.
    pub fn place(
        &mut self,
        place: Place,
        shown: impl IntoIterator<Item = CardType>,
        hidden: usize,
    ) {
        let known = &mut self.view.knowledge;
        assert_eq!(place.index(), known.places.len(), "places come in order");
        let cards = append(&mut known.place_cards, shown, hidden);
        known.places.push(cards);
    }

    /// Cards that chance gave to a place, one at a time or several at once.
    ///
    /// All cards dealt without another event between them become one event for
    /// each place, so their order is lost. That is intended: players who pick
    /// up their hand cannot tell which card came first. If it is visible that
    /// cards came later, say so with [`next_wave`](ViewWriter::next_wave).
    pub fn dealt(&mut self, to: Place, shown: impl IntoIterator<Item = CardType>, hidden: usize) {
        self.view
            .wave
            .extend(shown.into_iter().map(|card| (to, card)));
        if hidden > 0 {
            self.view.wave_hidden.push((to, hidden));
        }
    }

    /// Separates cards that were visibly dealt one after the other, as a fourth
    /// common card after the first three. Never use it between the cards of one
    /// hand.
    pub fn next_wave(&mut self) {
        let SeatView {
            knowledge,
            wave,
            wave_hidden,
            ..
        } = &mut *self.view;
        wave.sort_unstable();
        let places = wave
            .iter()
            .map(|entry| entry.0)
            .chain(wave_hidden.iter().map(|entry| entry.0));
        let mut next = places.min();
        while let Some(place) = next {
            let shown = wave
                .iter()
                .filter(|entry| entry.0 == place)
                .map(|entry| entry.1);
            let hidden = wave_hidden
                .iter()
                .filter(|entry| entry.0 == place)
                .map(|entry| entry.1);
            let cards = append(&mut knowledge.event_cards, shown, hidden.sum());
            let head = EventHead {
                to: Some(place),
                ..EventHead::new(EventKind::Dealt)
            };
            knowledge.events.push((head, cards));
            let places = wave
                .iter()
                .map(|entry| entry.0)
                .chain(wave_hidden.iter().map(|entry| entry.0));
            next = places.filter(|&other| other > place).min();
        }
        wave.clear();
        wave_hidden.clear();
    }

    /// Anything else that happened, with the cards that became known to this
    /// viewer and the number of those that did not.
    ///
    /// An event never changes later: what becomes known about it afterwards, such
    /// as a card that is turned up, is a new event.
    ///
    /// Every action of a seat needs one that this seat sees, even if the action
    /// was forced. Only unfinished [`picks`](ViewWriter::picks) and secret cards
    /// ([`committed`](ViewWriter::committed)) have none yet.
    pub fn event(
        &mut self,
        head: EventHead,
        shown: impl IntoIterator<Item = CardType>,
        hidden: usize,
    ) {
        self.next_wave();
        let known = &mut self.view.knowledge;
        let cards = append(&mut known.event_cards, shown, hidden);
        known.events.push((head, cards));
    }

    /// For a viewer that is choosing several cards: those it has picked so far,
    /// in any order, and how many are still to come.
    pub fn picks(&mut self, cards: impl IntoIterator<Item = CardType>, to_choose: usize) {
        append(&mut self.view.knowledge.picks, cards, 0);
        self.view.status.to_choose = to_choose;
    }

    /// The viewer's own finished choice, while other seats have yet to choose.
    ///
    /// A secret choice that is not one of cards, such as a sealed bid, needs an
    /// [`event`](ViewWriter::event) of its own at once, which only its owner sees.
    pub fn committed(&mut self, cards: impl IntoIterator<Item = CardType>) {
        append(&mut self.view.status.committed, cards, 0);
    }
}
