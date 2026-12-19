//! A whole state can be built from what one seat sees and any cards for the
//! places it cannot see. World samplers will rest on this.

use cardshark_core::cards::CardType;
use cardshark_core::game::{Actor, Game, Place, Seat};
use cardshark_core::view::{EventKind, SeatView, Viewer};

use crate::bridge::{self, Bridge};
use crate::expected::{bridge, case, data, hearts, seat};
use crate::hearts::{self, Hearts};
use crate::{act, deal, numbers, view_of};

fn set(cards: &[CardType]) -> Vec<usize> {
    cards.iter().map(|card| card.index()).collect()
}

/// Takes a random card out of a list.
fn take(from: &mut Vec<usize>, choose: &mut dyn FnMut(usize) -> usize) -> usize {
    let at = choose(from.len());
    from.swap_remove(at)
}

/// After the pass and before the first card is played.
fn hearts_world(
    game: &Hearts,
    view: &SeatView,
    choose: &mut dyn FnMut(usize) -> usize,
) -> hearts::State {
    let known = view.knowledge();
    let Viewer::Seat(viewer) = known.viewer() else {
        panic!("a seat is needed")
    };
    let passes: Vec<_> = known
        .events()
        .filter(|event| event.head.kind == EventKind::Named(0))
        .collect();
    let leader = view.status().owing().iter().next().unwrap().index();

    // Hands as they are now: what the viewer holds, what it gave away, the two
    // of clubs with the leader, and the rest at random.
    let mut hands = vec![vec![]; 4];
    hands[viewer.index()] = set(known.place(Place::hand_of(viewer)).shown);
    let given = passes
        .iter()
        .find(|event| event.head.from == Some(Place::hand_of(viewer)))
        .unwrap();
    hands[given.head.to.unwrap().index()] = set(given.cards.shown);
    if !hands.iter().flatten().any(|&card| card == 0) {
        hands[leader].push(0);
    }
    let mut rest: Vec<usize> = (0..52)
        .filter(|card| !hands.iter().flatten().any(|c| c == card))
        .collect();
    for hand in &mut hands {
        while hand.len() < 13 {
            hand.push(take(&mut rest, choose));
        }
    }

    // Choose the hidden passes, and take all of them back to find the deal.
    let chosen: Vec<(usize, usize, Vec<usize>)> = passes
        .iter()
        .map(|event| {
            let (from, to) = (
                event.head.from.unwrap().index(),
                event.head.to.unwrap().index(),
            );
            let mut held = hands[to].clone();
            let seen = set(event.cards.shown);
            let cards = if event.cards.hidden == 0 {
                seen
            } else {
                (0..3).map(|_| take(&mut held, choose)).collect()
            };
            (from, to, cards)
        })
        .collect();
    for (from, to, cards) in &chosen {
        hands[*to].retain(|card| !cards.contains(card));
        hands[*from].extend(cards);
    }
    let mut state = game.start(known.carried_in()).unwrap();
    deal(game, &mut state, (0..52).map(|i| hands[i % 4][i / 4]));
    for (from, _, cards) in chosen.iter().rev() {
        cards
            .iter()
            .for_each(|&card| act(game, &mut state, *from, card));
    }
    state
}

fn bridge_world(
    game: &Bridge,
    view: &SeatView,
    choose: &mut dyn FnMut(usize) -> usize,
) -> bridge::State {
    let known = view.knowledge();
    let mut hands: Vec<Vec<usize>> = (0..4)
        .map(|seat| set(known.place(Place::new(seat)).shown))
        .collect();
    for event in known
        .events()
        .filter(|event| event.head.kind == EventKind::Named(1))
    {
        hands[event.head.from.unwrap().index()].extend(set(event.cards.shown));
    }
    let mut rest: Vec<usize> = (0..52)
        .filter(|card| !hands.iter().flatten().any(|c| c == card))
        .collect();
    for hand in &mut hands {
        while hand.len() < 13 {
            hand.push(take(&mut rest, choose));
        }
    }
    let mut state = game.start(known.carried_in()).unwrap();
    deal(game, &mut state, (0..52).map(|i| hands[i % 4][i / 4]));
    for event in known.events() {
        if let (Some(seat), Some(action)) = (event.head.decided_by, event.head.action) {
            assert!(game.apply(&mut state, Actor::Seat(seat), action).is_ok());
        }
    }
    state
}

fn rebuilds<G: Game>(
    game: &G,
    state: &G::State,
    viewer: usize,
    build: impl Fn(&G, &SeatView, &mut dyn FnMut(usize) -> usize) -> G::State,
) {
    let viewer = Viewer::Seat(Seat::new(viewer));
    let view = view_of(game, state, viewer);
    let mut others = 0;
    let choose = &mut numbers(3);
    for _ in 0..200 {
        let built = build(game, &view, choose);
        let again = view_of(game, &built, viewer);
        assert_eq!(again, view);
        assert_eq!(again.knowledge().key(), view.knowledge().key());
        others += usize::from(built != *state);
    }
    assert!(
        others > 190,
        "only {others} of 200 states differ from the true one"
    );
}

#[test]
fn a_state_built_from_a_view_gives_the_same_view() {
    let data = data();
    let passed = case(&data, "H3");
    let (game, state) = hearts(&data, &passed["state"]);
    rebuilds(&game, &state, seat(&passed["viewer"]), hearts_world);
    let dummy_open = case(&data, "B2");
    let (game, state) = bridge(&data, &dummy_open["state"]);
    rebuilds(&game, &state, seat(&dummy_open["viewer"]), bridge_world);
}
