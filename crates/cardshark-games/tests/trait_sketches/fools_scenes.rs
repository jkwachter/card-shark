//! Whole deals of Fool's Tricks, worked out by hand from its seven rules and not
//! from its code, and what each viewer sees in one of them.
//!
//! Cards are written as in the deck: `F` is a fool, `1m` the one of moons. The
//! suits are moons, suns (u), stars (t), clouds and flakes; a crown is `K`.

use std::collections::HashSet;

use cardshark_core::cards::CardType;
use cardshark_core::game::{legal_actions, Action, Actor, Game, Mask, Node, Place, Seat};
use cardshark_core::view::{CardsSeen, EventKind, SeatView, Viewer};

use crate::fools_tricks::{FoolsTricks, Mistake, State, PASS, PLAY};
use crate::view_of;

struct Scene {
    shows: &'static str,
    hands: [&'static str; 3],
    turned: &'static str,
    passes: [&'static str; 3],
    /// For each play the seat, its card, and in brackets all legal cards.
    tricks: [&'static str; 4],
    returns: [i64; 3],
}

const SCENES: [Scene; 4] = [
    Scene {
        shows: "the lowest trump beats a higher card; of three fools the first one wins",
        hands: ["F 1m 2u 3t", "F 1u 2m 3f", "F 1t 2t 1c"],
        turned: "1c",
        passes: ["1m 2u", "1u 2m", "1t 2t"],
        tricks: [
            "0 2t (F 1t 2t 3t) 1 2u (F 1m 2u 3f) 2 1c (F 1u 2m 1c) wins 2",
            "2 F (F 1u 2m) 0 F (F 1t 3t) 1 F (F 1m 3f) wins 2",
            "2 2m (1u 2m) 0 1t (1t 3t) 1 1m (1m) wins 2",
            "2 1u (1u) 0 3t (3t) 1 3f (3f) wins 2",
        ],
        returns: [-4, -4, 8],
    },
    Scene {
        shows: "a fool turned up means no trump; a fool that is led leaves the suit open",
        hands: ["F 1u 3m Kf", "F 1t 2c 3m", "1m 2m 3f Kc"],
        turned: "F",
        passes: ["1u Kf", "2c 1t", "3f Kc"],
        tricks: [
            "0 F (F 3m 3f Kc) 1 3m (F 1u 3m Kf) 2 2m (1m 2m) wins 1",
            "1 Kf (F 1u Kf) 2 2c (1m 1t 2c) 0 3f (3f) wins 1",
            "1 1u (F 1u) 2 1m (1m 1t) 0 Kc (3m Kc) wins 1",
            "1 F (F) 2 1t (1t) 0 3m (3m) wins 2",
        ],
        returns: [-4, 5, -1],
    },
    Scene {
        shows: "two equal cards are two cards; the later one wins, also among trumps",
        hands: ["Ku 1m Ku 2t", "2c 1c 2t 3f", "1m Kt 2c 1f"],
        turned: "3c",
        passes: ["Ku Ku", "2t 3f", "2c 1f"],
        tricks: [
            "0 1m (1m 2t 1f 2c) 1 Ku (1c 2c Ku) 2 1m (1m) wins 2",
            "2 2t (2t 3f Kt) 0 2t (2t) 1 Ku (1c 2c Ku) wins 0",
            "0 2c (1f 2c) 1 2c (1c 2c) 2 Kt (3f Kt) wins 1",
            "1 1c (1c) 2 3f (3f) 0 1f (1f) wins 1",
        ],
        returns: [-1, 2, -1],
    },
    Scene {
        shows: "the fifth suit is trump; a fool is free although its owner could follow",
        hands: ["1u 3f 1u 3m", "3c F 2u 1f", "Kt 2m 2f 1m"],
        turned: "Kf",
        passes: ["3f 1u", "3c 1f", "1m Kt"],
        tricks: [
            "0 1u (1m 1u 3m Kt) 1 F (F 1u 2u) 2 1f (1f 2m 2f 3c) wins 2",
            "2 2m (2m 2f 3c) 0 3m (1m 3m) 1 2u (1u 2u 3f) wins 0",
            "0 1m (1m Kt) 1 3f (1u 3f) 2 2f (2f 3c) wins 1",
            "1 1u (1u) 2 3c (3c) 0 Kt (Kt) wins 1",
        ],
        returns: [-1, 2, -1],
    },
];

fn text(game: &FoolsTricks, cards: &[CardType]) -> String {
    let codes = cards.iter().map(|&card| game.deck().label(card).code());
    codes.collect::<Vec<_>>().join(" ")
}

/// The legal cards that the view of a seat gives.
fn may(game: &FoolsTricks, view: &SeatView) -> Vec<CardType> {
    let mut mask = Mask::new();
    legal_actions(game, view, &mut mask);
    let card = |action: Action| game.deck().card_type(action.index()).unwrap();
    mask.iter().map(card).collect()
}

fn act(game: &FoolsTricks, state: &mut State, by: Actor, code: &str) -> Result<(), String> {
    let card = game.deck().parse(code).unwrap();
    let done = game.apply(state, by, Action::card(card));
    done.map(|_| ())
        .map_err(|_| format!("{by:?} cannot take {code}"))
}

fn dealt(game: &FoolsTricks, scene: &Scene) -> State {
    let mut state = game.start(&[]).unwrap();
    let hands = scene.hands.map(|hand| hand.split(' ').collect::<Vec<_>>());
    let cards = (0..12).map(|i| hands[i % 3][i / 3]);
    for card in cards.chain([scene.turned]) {
        act(game, &mut state, Actor::Chance, card).unwrap();
    }
    state
}

/// Plays a scene up to this number of cards and compares every turn, every
/// list of legal cards, every winner, and the returns.
fn play(game: &FoolsTricks, scene: &Scene, plays: usize) -> Result<State, String> {
    let mut state = dealt(game, scene);
    // Mixed, because nobody waits for the others.
    for (seat, pick) in [(2, 0), (0, 0), (0, 1), (1, 0), (2, 1), (1, 1)] {
        let card = scene.passes[seat].split(' ').nth(pick).unwrap();
        act(game, &mut state, Actor::Seat(Seat::new(seat)), card)?;
    }
    let (mut tricks, mut played) = ([0; 3], 0);
    for trick in scene.tricks {
        let (line, winner) = trick.split_once(" wins ").unwrap();
        for part in line.split_terminator(')') {
            if played == plays {
                return Ok(state);
            }
            let (play, legal) = part.split_once('(').unwrap();
            let (seat, card) = play.trim().split_once(' ').unwrap();
            let seat = Seat::new(seat.parse().unwrap());
            let node = game.node(&state);
            if node != Node::Decision(seat.into()) {
                return Err(format!("{node:?} instead of {seat:?} in: {trick}"));
            }
            let seen = may(game, &view_of(game, &state, Viewer::Seat(seat)));
            let mut expected: Vec<_> = legal
                .split(' ')
                .map(|code| game.deck().parse(code).unwrap())
                .collect();
            expected.sort_unstable();
            if seen != expected {
                let seen = text(game, &seen);
                return Err(format!("{seat:?} may play {seen} in: {trick}"));
            }
            act(game, &mut state, Actor::Seat(seat), card)?;
            played += 1;
        }
        tricks[winner.parse::<usize>().unwrap()] += 1;
        let view = view_of(game, &state, Viewer::Public);
        if view.knowledge().facts() != tricks {
            let seen = view.knowledge().facts();
            return Err(format!("tricks {seen:?} after: {trick}"));
        }
    }
    let mut returns = [99; 3];
    game.returns(&state, &mut returns);
    if (game.node(&state), returns) != (Node::Terminal, scene.returns) {
        return Err(format!("the end has returns {returns:?}"));
    }
    Ok(state)
}

#[test]
fn every_scene_goes_as_the_rules_say() {
    for scene in &SCENES {
        println!("{}", scene.shows);
        assert_eq!(play(&FoolsTricks::new(None), scene, 12).err(), None);
    }
}

/// The checks that every game must pass do not know these rules. Of the four
/// habits, they notice only lost cards.
#[test]
fn each_habit_of_the_french_deck_spoils_a_scene() {
    for (habit, scene, message) in [
        (Mistake::FourSuits, 0, "Seat(2) may play F 1c in: 0 2t"),
        (Mistake::NoSuitIsASuit, 0, "Seat(0) may play F in: 2 F"),
        (
            Mistake::FirstOfEqualCardsWins,
            2,
            "tricks [1, 0, 0] after: 0 1m",
        ),
        (Mistake::HandsAreSets, 2, "Seat(Seat(0)) cannot take Ku"),
    ] {
        let found = play(&FoolsTricks::new(Some(habit)), &SCENES[scene], 12);
        let found = found.err().unwrap_or_default();
        assert!(
            found.contains(message),
            "{habit:?} was reported as: {found}"
        );
    }
}

#[test]
fn every_action_has_its_own_name() {
    let game = FoolsTricks::new(None);
    let name = |index| {
        let mut name = String::new();
        game.action_name(Actor::Chance, Action::new(index), &mut name);
        name
    };
    let some = [name(0), name(1), name(20)];
    assert_eq!(some, ["fool", "one of moons", "crown of flakes"]);
    let names: HashSet<_> = (0..game.action_count()).map(name).collect();
    assert_eq!(names.len(), 21);
}

/// Everything in a view, in three lines: what is open to all, the cards that
/// are not, and the viewer's own choice. Hidden cards are a number after `+`.
fn describe(game: &FoolsTricks, view: &SeatView) -> [String; 3] {
    let (known, status) = (view.knowledge(), view.status());
    let seen = |cards: CardsSeen<'_>| match (text(game, cards.shown), cards.hidden) {
        (shown, 0) => shown,
        (shown, hidden) => format!("{shown}+{hidden}"),
    };
    assert!(known.carried_in().is_empty());
    for seat in status.owing().iter() {
        assert_eq!(status.plays_from(seat), Some(Place::hand_of(seat)));
    }
    let (mut deals, mut passes, mut plays) = (vec![], vec![], vec![]);
    for (i, event) in known.events().enumerate() {
        let (head, cards) = (event.head, seen(event.cards));
        let by = head.decided_by.map(Seat::index);
        let way = (head.from.map(Place::index), head.to.map(Place::index));
        let action = head.action.map(Action::index);
        match head.kind {
            EventKind::Dealt => {
                assert_eq!((i, by, action), (deals.len(), None, None));
                assert_eq!(way, (None, Some([0, 1, 2, 4][i])));
                deals.push(cards);
            }
            PASS => {
                let giver = passes.len();
                assert_eq!((i, by, action), (4 + giver, Some(giver), None));
                assert_eq!(way, (Some(giver), Some([1, 2, 0][giver])));
                passes.push(cards);
            }
            PLAY => {
                assert_eq!((i, way), (7 + plays.len(), (by, Some(5))));
                assert_eq!(action, Some(event.cards.shown[0].index()));
                plays.push(format!("{}:{cards}", by.unwrap()));
            }
            other => panic!("{other:?}"),
        }
    }
    let places: Vec<_> = known.places().map(seen).collect();
    let owing: Vec<_> = status.owing().iter().map(Seat::index).collect();
    let (open, tricks, plays) = (places[3..].join(", "), known.facts(), plays.join(" "));
    let hands = [&places[..3], &deals, &passes].map(|cards| cards.join(", "));
    let own = [known.picks(), status.committed(), &may(game, view)].map(|cards| text(game, cards));
    [
        format!("{owing:?} to decide; stock, turned, played: {open}; tricks {tricks:?}: {plays}"),
        format!("{}; dealt {}; passed {}", hands[0], hands[1], hands[2]),
        format!(
            "picked {}; committed {}; {} to choose from {}",
            own[0],
            own[1],
            status.to_choose(),
            own[2]
        ),
    ]
}

/// `cards` has a line for each of the three seats, then one for the spectator.
/// Seats that are not in `choices` have nothing to choose and nothing chosen.
fn expect(state: &State, open: &str, cards: [&str; 4], choices: &[(usize, &str)]) {
    let game = FoolsTricks::new(None);
    let seats = (0..3).map(|seat| Viewer::Seat(Seat::new(seat)));
    for (i, viewer) in seats.chain([Viewer::Public]).enumerate() {
        let seen = describe(&game, &view_of(&game, state, viewer));
        let choice = choices.iter().find(|choice| choice.0 == i);
        let choice = choice.map_or("picked ; committed ; 0 to choose from ", |c| c.1);
        assert_eq!(seen, [open, cards[i], choice], "{viewer:?}");
    }
}

#[test]
fn every_viewer_sees_what_it_should() {
    let (game, scene) = (FoolsTricks::new(None), &SCENES[3]);

    // Seat 0 has chosen, seat 1 has picked one card, seat 2 none.
    let mut state = dealt(&game, scene);
    for (seat, card) in [(0, "3f"), (1, "3c"), (0, "1u")] {
        act(&game, &mut state, Actor::Seat(Seat::new(seat)), card).unwrap();
    }
    expect(
        &state,
        "[1, 2] to decide; stock, turned, played: +30, Kf, ; tricks [0, 0, 0]: ",
        [
            "1u 1u 3m 3f, +4, +4; dealt 1u 1u 3m 3f, +4, +4, Kf; passed ",
            "+4, F 1f 2u 3c, +4; dealt +4, F 1f 2u 3c, +4, Kf; passed ",
            "+4, +4, 1m 2m 2f Kt; dealt +4, +4, 1m 2m 2f Kt, Kf; passed ",
            "+4, +4, +4; dealt +4, +4, +4, Kf; passed ",
        ],
        &[
            (0, "picked ; committed 1u 3f; 0 to choose from "),
            (1, "picked 3c; committed ; 1 to choose from F 1f 2u"),
            (2, "picked ; committed ; 2 to choose from 1m 2m 2f Kt"),
        ],
    );

    // Third trick, one card lies on the table.
    expect(
        &play(&game, scene, 7).unwrap(),
        "[1] to decide; stock, turned, played: +30, Kf, F 1m 1u 1f 2m 2u 3m; \
         tricks [1, 0, 1]: 0:1u 1:F 2:1f 2:2m 0:3m 1:2u 0:1m",
        [
            "Kt, +2, +2; dealt 1u 1u 3m 3f, +4, +4, Kf; passed 1u 3f, +2, 1m Kt",
            "+1, 1u 3f, +2; dealt +4, F 1f 2u 3c, +4, Kf; passed 1u 3f, 1f 3c, +2",
            "+1, +2, 2f 3c; dealt +4, +4, 1m 2m 2f Kt, Kf; passed +2, 1f 3c, 1m Kt",
            "+1, +2, +2; dealt +4, +4, +4, Kf; passed +2, +2, +2",
        ],
        &[(1, "picked ; committed ; 1 to choose from 1u 3f")],
    );

    // The end. What was hidden stays hidden.
    expect(
        &play(&game, scene, 12).unwrap(),
        "[] to decide; stock, turned, played: +30, Kf, F 1m 1u 1u 1f 2m 2u 2f 3m 3c 3f Kt; \
         tricks [1, 2, 1]: 0:1u 1:F 2:1f 2:2m 0:3m 1:2u 0:1m 1:3f 2:2f 1:1u 2:3c 0:Kt",
        [
            ", , ; dealt 1u 1u 3m 3f, +4, +4, Kf; passed 1u 3f, +2, 1m Kt",
            ", , ; dealt +4, F 1f 2u 3c, +4, Kf; passed 1u 3f, 1f 3c, +2",
            ", , ; dealt +4, +4, 1m 2m 2f Kt, Kf; passed +2, 1f 3c, 1m Kt",
            ", , ; dealt +4, +4, +4, Kf; passed +2, +2, +2",
        ],
        &[],
    );
}
