//! Checks that every game must pass, whatever its rules.
//!
//! A game module calls [`all`] in its tests. The checks play games in which
//! every decision is left to the caller: `choose` is given n and returns a
//! number below n. With evenly random numbers, some hundred games reach most
//! situations.
//!
//! They find slips that are easy to make and hard to see. They do not know the
//! rules, so every game also needs expected positions and views, for every seat
//! and late in the deal. What they cannot find:
//!
//! - a rule that is misread in `apply` and `mask` alike, or returns that should
//!   sum to zero and do not;
//! - a wrong `plays_from` that the mask does not use;
//! - an empty name for an action, or one name for two actions;
//! - a card shown to one seat too many by an event that is not a deal, such as a
//!   pass;
//! - another sign of a hidden card in a view: in the action, the seat or a place
//!   of an event, in the picks, or in the sizes of two places that begin to
//!   depend on it only late in a game. Facts repeat what the view betrays;
//! - a visible order of cards outside the hands, or in a deal after the first;
//! - dealt cards that a view forgets while chance is still dealing.
//!
//! [`encoder_is_sound`] is not part of [`all`], because it needs an encoder.

use std::error::Error;
use std::fmt;

use super::{draw_outcome, legal_actions, Action, Actor, Game, Mask, Node, Place, Seat};
use crate::view::{CardsSeen, Encoder, EventKind, Field, SeatView, Viewer};

/// What is wrong with a game.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fault(String);

impl fmt::Display for Fault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl Error for Fault {}

macro_rules! require {
    ($holds:expr, $($text:tt)+) => {
        if !$holds {
            return Err(Fault(format!($($text)+)));
        }
    };
}

/// Runs every check of this module on `games` games that start from `carried`.
pub fn all<G: Game>(
    game: &G,
    carried: &[i64],
    games: usize,
    choose: &mut dyn FnMut(usize) -> usize,
) -> Result<(), Fault> {
    carried_in_is_shown(game, carried)?;
    for _ in 0..games {
        mask_equals_rules(game, carried, choose)?;
        no_card_is_lost(game, carried, choose)?;
        dealt_order_is_hidden(game, carried, choose)?;
        key_holds_everything(game, carried, choose)?;
        only_reported_cards_are_shown(game, carried, choose)?;
        weights_and_returns_are_sound(game, carried, choose)?;
        own_choices_are_kept(game, carried, choose)?;
        nothing_is_forgotten(game, carried, choose)?;
        events_fit_the_game(game, carried, choose)?;
    }
    Ok(())
}

/// Before the deal, every view shows exactly the numbers it starts from, and a
/// list of the wrong length is refused. For later, see [`nothing_is_forgotten`].
pub fn carried_in_is_shown<G: Game>(game: &G, carried: &[i64]) -> Result<(), Fault> {
    let state = begin(game, carried)?;
    for viewer in viewers(game) {
        let view = view(game, &state, viewer);
        let shown = view.knowledge().carried_in();
        require!(
            shown == carried,
            "{viewer:?} sees {shown:?}, but the deal started from {carried:?}"
        );
    }
    let longer = [carried, &[0]].concat();
    require!(
        game.start(&longer).is_err(),
        "a deal starts although one number too many was carried in"
    );
    if let Some((_, shorter)) = carried.split_last() {
        require!(
            game.start(shorter).is_err(),
            "a deal starts although a carried-in number is missing"
        );
    }
    Ok(())
}

/// In every state of one game, for every seat and for chance:
///
/// - the mask made from the view holds exactly the actions that the rules accept;
/// - a refused action leaves the state as it was;
/// - undo restores the state.
pub fn mask_equals_rules<G: Game>(
    game: &G,
    carried: &[i64],
    choose: &mut dyn FnMut(usize) -> usize,
) -> Result<(), Fault> {
    let mut mask = Mask::new();
    walk(game, carried, choose, &mut |state| {
        let node = game.node(state);
        let owing = match node {
            Node::Decision(seats) => {
                require!(!seats.is_empty(), "nobody decides at a decision node");
                let last = seats.iter().last().map_or(0, Seat::index);
                require!(
                    last < game.seats(),
                    "seat {last} decides and does not exist"
                );
                seats
            }
            Node::Chance | Node::Terminal => Default::default(),
        };
        // One seat and one action more than there are: those must be refused too.
        for seat in (0..=game.seats())
            .filter(|&i| i < Seat::LIMIT)
            .map(Seat::new)
        {
            mask.reset(game.action_count());
            if seat.index() < game.seats() {
                legal_actions(game, &view(game, state, Viewer::Seat(seat)), &mut mask);
            }
            require!(
                !owing.contains(seat) || !mask.is_empty(),
                "{seat:?} must decide and has no legal action"
            );
            for index in (0..=game.action_count()).filter(|&i| i < Action::LIMIT) {
                let action = Action::new(index);
                try_action(
                    game,
                    state,
                    Actor::Seat(seat),
                    action,
                    mask.contains(action),
                )?;
            }
        }
        let mut outcomes = Vec::new();
        if node == Node::Chance {
            game.outcomes(state, |action, weight| outcomes.push((action, weight)));
            require!(!outcomes.is_empty(), "nothing can happen at a chance node");
            require!(
                outcomes.iter().all(|entry| entry.1 > 0),
                "an outcome has weight 0"
            );
            require!(
                outcomes.windows(2).all(|two| two[0].0 < two[1].0),
                "outcomes are not in rising order"
            );
        }
        let last = outcomes.last().map_or(0, |entry| entry.0.index());
        for action in (0..=last.max(game.deck().type_count())).map(Action::new) {
            let listed = outcomes.iter().any(|entry| entry.0 == action);
            try_action(game, state, Actor::Chance, action, listed)?;
        }
        Ok(())
    })
}

/// In every state of one game, every event in every view is of a kind that the
/// game names, and its places, its seat and its action exist. Otherwise whoever
/// puts the event into words finds none.
pub fn events_fit_the_game<G: Game>(
    game: &G,
    carried: &[i64],
    choose: &mut dyn FnMut(usize) -> usize,
) -> Result<(), Fault> {
    let names = game.names();
    walk(game, carried, choose, &mut |state| {
        for viewer in viewers(game) {
            for event in view(game, state, viewer).knowledge().events() {
                let head = event.head;
                let kind = match head.kind {
                    EventKind::Dealt => None,
                    EventKind::Named(kind) => Some(usize::from(kind)),
                };
                for (index, count, what) in [
                    (kind, names.events.len(), "kinds of event"),
                    (head.from.map(Place::index), names.places.len(), "places"),
                    (head.to.map(Place::index), names.places.len(), "places"),
                    (head.decided_by.map(Seat::index), game.seats(), "seats"),
                    (
                        head.action.map(Action::index),
                        game.action_count(),
                        "actions",
                    ),
                ] {
                    require!(
                        index.is_none_or(|index| index < count),
                        "{viewer:?} sees {event:?}, but there are only {count} {what}"
                    );
                }
            }
        }
        Ok(())
    })
}

/// In every state of one game, the places together hold as many cards as the
/// deck, every viewer counts the same number in each place, and nobody is shown
/// a card more often than it exists.
pub fn no_card_is_lost<G: Game>(
    game: &G,
    carried: &[i64],
    choose: &mut dyn FnMut(usize) -> usize,
) -> Result<(), Fault> {
    let deck = game.deck();
    walk(game, carried, choose, &mut |state| {
        let public = view(game, state, Viewer::Public);
        let total: usize = place_sizes(&public).iter().sum();
        require!(
            total == deck.card_count(),
            "{total} cards lie in all places; the deck has {}",
            deck.card_count()
        );
        for viewer in viewers(game) {
            let view = view(game, state, viewer);
            let (sizes, others) = (place_sizes(&view), place_sizes(&public));
            require!(
                sizes == others,
                "{viewer:?} counts {sizes:?} cards in the places, a spectator {others:?}"
            );
            let (dealt, others) = (dealt_sizes(&view), dealt_sizes(&public));
            require!(
                dealt == others,
                "{viewer:?} saw {dealt:?} cards dealt, a spectator {others:?}"
            );
            for card in deck.card_types() {
                let places = view.knowledge().places();
                let seen: usize = places
                    .map(|cards| cards.shown.iter().filter(|&&c| c == card).count())
                    .sum();
                require!(
                    seen <= deck.copies(card),
                    "{viewer:?} sees {:?} {seen} times",
                    deck.label(card).name()
                );
            }
        }
        Ok(())
    })
}

/// Deals the same hands twice, with the cards of each hand in another order,
/// and plays on in the same way. At no moment may any view differ.
///
/// This covers the hands of the seats in the first deal. It assumes that the
/// order of cards within a hand has no meaning in the game, and that the place
/// a card goes to does not depend on the card.
pub fn dealt_order_is_hidden<G: Game>(
    game: &G,
    carried: &[i64],
    choose: &mut dyn FnMut(usize) -> usize,
) -> Result<(), Fault> {
    let mut one = begin(game, carried)?;
    let mut two = one;
    let (mut cards, mut hands) = (Vec::new(), vec![Vec::new(); game.seats()]);
    while game.node(&one) == Node::Chance {
        let before = place_sizes(&view(game, &one, Viewer::Public));
        let action = draw_outcome(game, &one, |n| below(choose, n));
        step(game, &mut one, Actor::Chance, action)?;
        let after = place_sizes(&view(game, &one, Viewer::Public));
        if let Some(hand) = (0..game.seats()).find(|&seat| after[seat] > before[seat]) {
            hands[hand].push(cards.len());
        }
        cards.push(action);
    }
    for hand in &hands {
        for i in (1..hand.len()).rev() {
            cards.swap(hand[i], hand[choose(i + 1)]);
        }
    }
    for action in cards {
        step(game, &mut two, Actor::Chance, action)?;
    }
    loop {
        for viewer in viewers(game) {
            let (one, two) = (view(game, &one, viewer), view(game, &two, viewer));
            let same = one == two && one.knowledge().key() == two.knowledge().key();
            require!(
                same,
                "{viewer:?} can tell in which order the cards of a hand were dealt"
            );
        }
        let Some((by, action)) = any_action(game, &one, choose) else {
            return Ok(());
        };
        step(game, &mut one, by, action)?;
        step(game, &mut two, by, action)?;
    }
}

/// Situations with the same key show the viewer the same places and numbers.
/// Otherwise the game shows something without reporting it as an event, and
/// whoever keeps a table by key would mix situations that differ.
///
/// In every state of one game, this compares the moment before the next action
/// with the moments after two actions that are possible there. It does not
/// compare situations that lie further apart.
pub fn key_holds_everything<G: Game>(
    game: &G,
    carried: &[i64],
    choose: &mut dyn FnMut(usize) -> usize,
) -> Result<(), Fault> {
    let mut state = begin(game, carried)?;
    loop {
        let mut moments = [state; 3];
        for after in &mut moments[1..] {
            let Some((by, action)) = any_action(game, &state, choose) else {
                return Ok(());
            };
            step(game, after, by, action)?;
        }
        for viewer in viewers(game) {
            let views = moments.map(|moment| view(game, &moment, viewer));
            for (one, two) in [(0, 1), (0, 2), (1, 2)] {
                let (one, two) = (views[one].knowledge(), views[two].knowledge());
                if one != two && one.key() == two.key() {
                    let changed = one.places().zip(two.places()).position(|(a, b)| a != b);
                    let changed = changed.map_or("a fact", |at| game.names().places[at].as_str());
                    return Err(Fault(format!(
                        "{viewer:?} sees a change that no event reports: {changed}"
                    )));
                }
            }
        }
        state = moments[2];
    }
}

/// In every state of one game:
///
/// - a card shown in a place was shown to the same viewer in an event;
/// - a spectator is shown nothing that a seat is not shown;
/// - a card dealt to another place is shown to a seat only if a spectator sees it
///   too. A game in which players see only the cards of others breaks this rule.
pub fn only_reported_cards_are_shown<G: Game>(
    game: &G,
    carried: &[i64],
    choose: &mut dyn FnMut(usize) -> usize,
) -> Result<(), Fault> {
    // How often each card is shown: in each place, in deals to each place, in
    // all places, in all events.
    let types = game.deck().type_count();
    let count = |view: &SeatView| {
        let places = view.knowledge().places().len();
        let mut counts = [places, places, 1, 1].map(|rows| vec![0usize; rows * types]);
        let mut add = |table: usize, row: usize, cards: CardsSeen<'_>| {
            for card in cards.shown {
                counts[table][row * types + card.index()] += 1;
            }
        };
        for (place, cards) in view.knowledge().places().enumerate() {
            add(0, place, cards);
            add(2, 0, cards);
        }
        for event in view.knowledge().events() {
            add(3, 0, event.cards);
            if let (EventKind::Dealt, Some(to)) = (event.head.kind, event.head.to) {
                add(1, to.index(), event.cards);
            }
        }
        counts
    };
    walk(game, carried, choose, &mut |state| {
        let [places, dealt, _, events] = count(&view(game, state, Viewer::Public));
        for viewer in viewers(game) {
            let [own_places, mut own_dealt, shown, reported] = count(&view(game, state, viewer));
            if let Viewer::Seat(seat) = viewer {
                own_dealt[seat.index() * types..][..types].fill(0);
            }
            for (most, some, what) in [
                (&reported, &shown, "and no event reports it"),
                (
                    &own_places,
                    &places,
                    "to a spectator, but not to this viewer",
                ),
                (&reported, &events, "to a spectator, but not to this viewer"),
                (&dealt, &own_dealt, "although it was dealt to somebody else"),
            ] {
                let wrong = most.iter().zip(some).position(|(most, some)| some > most);
                if let Some(card) = wrong.and_then(|at| game.deck().card_types().nth(at % types)) {
                    let name = game.deck().label(card).name();
                    return Err(Fault(format!("{viewer:?}: {name:?} is shown {what}")));
                }
            }
        }
        Ok(())
    })
}

/// Plays one game. At every chance node, the weight of each card must be the
/// number of its copies that chance has not dealt yet. At the end, the returns
/// must not depend on what their list held before.
pub fn weights_and_returns_are_sound<G: Game>(
    game: &G,
    carried: &[i64],
    choose: &mut dyn FnMut(usize) -> usize,
) -> Result<(), Fault> {
    let mut state = begin(game, carried)?;
    let cards = game.deck().card_types();
    let mut left: Vec<_> = cards
        .map(|card| (Action::card(card), game.deck().copies(card)))
        .collect();
    while let Some((by, action)) = any_action(game, &state, choose) {
        if by == Actor::Chance {
            let mut listed = Vec::new();
            game.outcomes(&state, |card, weight| {
                listed.push((card, usize::try_from(weight).expect("fits")))
            });
            left.retain(|entry| entry.1 > 0);
            require!(
                listed == left,
                "the weights are {listed:?}, but these cards are left: {left:?}"
            );
            left.iter_mut()
                .filter(|entry| entry.0 == action)
                .for_each(|entry| entry.1 -= 1);
        }
        step(game, &mut state, by, action)?;
    }
    let results = [-7_777, 7_777].map(|before| {
        let mut out = vec![before; game.seats()];
        game.returns(&state, &mut out);
        out
    });
    require!(
        results[0] == results[1],
        "the returns keep or add to what the list held before"
    );
    Ok(())
}

/// In every state of one game, each choice open to the seat that moves next
/// changes the key of this seat, and each in another way. Otherwise the seat
/// could not know later what it did itself, and solvers rely on that.
///
/// A choice that is still secret is in no key. It is compared once the others
/// have chosen too, or as soon as the seat must decide again. Several picks for
/// one choice count as a set.
pub fn own_choices_are_kept<G: Game>(
    game: &G,
    carried: &[i64],
    choose: &mut dyn FnMut(usize) -> usize,
) -> Result<(), Fault> {
    let mut state = begin(game, carried)?;
    let mut mask = Mask::new();
    while let Some((by, action)) = any_action(game, &state, choose) {
        if let Actor::Seat(seat) = by {
            let viewer = Viewer::Seat(seat);
            let before = view(game, &state, viewer);
            legal_actions(game, &before, &mut mask);
            let actions: Vec<_> = mask.iter().collect();
            let mut after = vec![state; actions.len()];
            for (state, &action) in after.iter_mut().zip(&actions) {
                step(game, state, Actor::Seat(seat), action)?;
            }
            while let Some(one) = after.first() {
                let seen = view(game, one, viewer);
                let status = seen.status();
                if status.committed().is_empty() || status.owing().contains(seat) {
                    break;
                }
                let Some((by, action)) = any_action(game, one, choose) else {
                    break;
                };
                for state in &mut after {
                    step(game, state, by, action)?;
                }
            }
            let views = after.iter().map(|one| view(game, one, viewer));
            let keys: Vec<_> = views.map(|view| view.knowledge().key()).collect();
            let before = before.knowledge().key();
            for (i, key) in keys.iter().enumerate() {
                require!(
                    *key != before,
                    "{viewer:?} cannot tell from its key that it chose {:?}",
                    actions[i]
                );
                if let Some(same) = keys[..i].iter().position(|other| other == key) {
                    let (one, two) = (actions[same], actions[i]);
                    return Err(Fault(format!(
                        "{viewer:?} cannot tell from its key whether it chose {one:?} or {two:?}"
                    )));
                }
            }
        }
        step(game, &mut state, by, action)?;
    }
    Ok(())
}

/// In every state of one game, every view shows the numbers the deal started
/// from, and still shows every earlier event as it was. What becomes known about
/// an event later is an event of its own.
pub fn nothing_is_forgotten<G: Game>(
    game: &G,
    carried: &[i64],
    choose: &mut dyn FnMut(usize) -> usize,
) -> Result<(), Fault> {
    let (mut before, mut dealing) = (Vec::<SeatView>::new(), false);
    walk(game, carried, choose, &mut |state| {
        let now: Vec<_> = viewers(game).map(|who| view(game, state, who)).collect();
        for (i, view) in now.iter().enumerate() {
            let known = view.knowledge();
            let (viewer, shown) = (known.viewer(), known.carried_in());
            require!(
                shown == carried,
                "{viewer:?} sees {shown:?}, but the deal started from {carried:?}"
            );
            let Some(old) = before.get(i) else {
                continue;
            };
            let mut old: Vec<_> = old.knowledge().events().collect();
            // Cards dealt in one go are one event, which may have grown.
            while dealing && old.last().is_some_and(|e| e.head.kind == EventKind::Dealt) {
                old.pop();
            }
            let mut events = known.events();
            if let Some(lost) = old.into_iter().find(|&event| events.next() != Some(event)) {
                return Err(Fault(format!("{viewer:?} no longer sees {lost:?}")));
            }
        }
        (before, dealing) = (now, game.node(state) == Node::Chance);
        Ok(())
    })
}

/// The fields of an encoder are its whole observation, and in every state of one
/// game and for every viewer, it overwrites every number. An old number could
/// belong to another seat.
pub fn encoder_is_sound<G: Game, E: Encoder<G>>(
    game: &G,
    encoder: &E,
    carried: &[i64],
    choose: &mut dyn FnMut(usize) -> usize,
) -> Result<(), Fault> {
    let size = encoder.shape().iter().product();
    let fields = encoder.fields();
    let named: usize = fields.iter().map(Field::size).sum();
    require!(
        named == size,
        "the fields have {named} numbers, the observation has {size}"
    );
    walk(game, carried, choose, &mut |state| {
        for viewer in viewers(game) {
            let view = view(game, state, viewer);
            // One that no observation holds, and one that looks like a share.
            let [mut one, mut two] = [-7_777.0, 0.5].map(|before| vec![before; size]);
            encoder.encode(game, view.knowledge(), &mut one);
            encoder.encode(game, view.knowledge(), &mut two);
            let parts = Field::split(fields, &mut one).zip(Field::split(fields, &mut two));
            for (field, (one, two)) in fields.iter().zip(parts) {
                require!(
                    one == two,
                    "{viewer:?}: old numbers stay in the field {:?}",
                    field.name
                );
            }
        }
        Ok(())
    })
}

fn begin<G: Game>(game: &G, carried: &[i64]) -> Result<G::State, Fault> {
    game.start(carried)
        .map_err(|error| Fault(format!("no deal starts from {carried:?}: {error}")))
}

fn viewers<G: Game>(game: &G) -> impl Iterator<Item = Viewer> {
    let seats = (0..game.seats()).map(|seat| Viewer::Seat(Seat::new(seat)));
    seats.chain([Viewer::Public])
}

fn view<G: Game>(game: &G, state: &G::State, viewer: Viewer) -> SeatView {
    let mut view = SeatView::new();
    view.fill(game, state, viewer);
    view
}

fn place_sizes(view: &SeatView) -> Vec<usize> {
    view.knowledge()
        .places()
        .map(|cards| cards.shown.len() + cards.hidden)
        .collect()
}

fn dealt_sizes(view: &SeatView) -> Vec<(Option<Place>, usize)> {
    let dealt = view
        .knowledge()
        .events()
        .filter(|event| event.head.kind == EventKind::Dealt);
    dealt
        .map(|event| (event.head.to, event.cards.shown.len() + event.cards.hidden))
        .collect()
}

fn below(choose: &mut dyn FnMut(usize) -> usize, n: u32) -> u32 {
    let chosen = choose(usize::try_from(n).expect("fits"));
    u32::try_from(chosen).expect("below n")
}

/// Any action that may come next, or `None` at the end.
fn any_action<G: Game>(
    game: &G,
    state: &G::State,
    choose: &mut dyn FnMut(usize) -> usize,
) -> Option<(Actor, Action)> {
    match game.node(state) {
        Node::Terminal => None,
        Node::Chance => Some((
            Actor::Chance,
            draw_outcome(game, state, |n| below(choose, n)),
        )),
        Node::Decision(seats) => {
            let seats: Vec<Seat> = seats.iter().collect();
            let seat = seats[choose(seats.len())];
            let mut mask = Mask::new();
            legal_actions(game, &view(game, state, Viewer::Seat(seat)), &mut mask);
            let action = match mask.count() {
                0 => return None,
                n => mask.iter().nth(choose(n))?,
            };
            Some((Actor::Seat(seat), action))
        }
    }
}

fn step<G: Game>(game: &G, state: &mut G::State, by: Actor, action: Action) -> Result<(), Fault> {
    let done = game.apply(state, by, action);
    done.map(|_| ()).map_err(|_| {
        Fault(format!(
            "{by:?} may not do {action:?}, which should be legal"
        ))
    })
}

/// Plays one game and visits every state of it.
fn walk<G: Game>(
    game: &G,
    carried: &[i64],
    choose: &mut dyn FnMut(usize) -> usize,
    visit: &mut dyn FnMut(&G::State) -> Result<(), Fault>,
) -> Result<(), Fault> {
    let mut state = begin(game, carried)?;
    loop {
        visit(&state)?;
        let Some((by, action)) = any_action(game, &state, choose) else {
            return Ok(());
        };
        step(game, &mut state, by, action)?;
    }
}

fn try_action<G: Game>(
    game: &G,
    state: &G::State,
    by: Actor,
    action: Action,
    expected: bool,
) -> Result<(), Fault> {
    let mut tried = *state;
    match game.apply(&mut tried, by, action) {
        Ok(undo) => {
            require!(
                expected,
                "{by:?} may do {action:?}, but the view does not say so"
            );
            game.undo(&mut tried, undo);
            require!(
                tried == *state,
                "undoing {action:?} of {by:?} does not restore the state"
            );
        }
        Err(error) => {
            require!(
                !expected,
                "{by:?} may not do {action:?}, but the view says so"
            );
            require!(
                tried == *state,
                "{action:?} of {by:?} was refused and still changed the state"
            );
            require!(
                error.by == by && error.action == action,
                "the error for {action:?} of {by:?} names {error:?}"
            );
        }
    }
    Ok(())
}
