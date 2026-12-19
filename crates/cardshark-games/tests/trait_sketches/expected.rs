//! Plays the situations of `expected_views.json` and compares every view.

use cardshark_core::cards::CardType;
use cardshark_core::game::{legal_actions, Game, Mask, Place, Seat};
use cardshark_core::view::{CardsSeen, EventKind, SeatView, Viewer};
use serde_json::Value;

use crate::bridge::{self, Bridge};
use crate::hearts::{self, Hearts};
use crate::{act, deal, view_of};

/// What the comparison of two situations looks at.
#[derive(Debug, PartialEq)]
pub struct Parts {
    pub view: SeatView,
    pub key: Vec<u8>,
    /// No encoder can tell more apart than this, because it receives no more.
    pub observation: String,
    pub mask: Vec<usize>,
}

impl Parts {
    pub fn of<G: Game>(game: &G, state: &G::State, viewer: usize) -> Parts {
        let view = view_of(game, state, Viewer::Seat(Seat::new(viewer)));
        let mut mask = Mask::new();
        legal_actions(game, &view, &mut mask);
        Parts {
            key: view.knowledge().key(),
            observation: format!("{:?}", view.knowledge()),
            mask: mask.iter().map(|action| action.index()).collect(),
            view,
        }
    }

    fn equals(&self, other: &Parts, part: &str) -> bool {
        match part {
            "view" => self.view == other.view,
            "key" => self.key == other.key,
            "observation" => self.observation == other.observation,
            "mask" => self.mask == other.mask,
            _ => panic!("unknown part {part}"),
        }
    }
}

pub fn data() -> Value {
    serde_json::from_str(include_str!("expected_views.json")).unwrap()
}

pub fn case<'a>(data: &'a Value, id: &str) -> &'a Value {
    list(&data["cases"])
        .iter()
        .find(|case| case["id"] == id)
        .unwrap()
}

fn list(value: &Value) -> &[Value] {
    value.as_array().map_or(&[], Vec::as_slice)
}

fn text(value: &Value) -> &str {
    value.as_str().unwrap()
}

fn size(value: &Value) -> usize {
    usize::try_from(value.as_u64().unwrap()).unwrap()
}

/// The number of a card such as "TC".
fn card(value: &Value) -> usize {
    let place = |of: &str, at: usize| of.find(&text(value)[at..=at]).unwrap();
    place("23456789TJQKA", 0) * 4 + place("CDHS", 1)
}

fn cards(value: &Value) -> Vec<usize> {
    let mut cards: Vec<usize> = list(value).iter().map(card).collect();
    cards.sort_unstable();
    cards
}

pub fn seat(value: &Value) -> usize {
    value.as_str().map_or_else(|| size(value), seat_named)
}

fn seat_named(name: &str) -> usize {
    "0123".find(name).or_else(|| "NESW".find(name)).unwrap()
}

fn call(value: &Value) -> usize {
    let Some((level, strain)) = text(value).split_at_checked(1).filter(|_| value != "Pass") else {
        return bridge::PASS;
    };
    let strain = ["C", "D", "H", "S", "NT"]
        .iter()
        .position(|&name| name == strain)
        .unwrap();
    bridge::BID + 5 * (level.parse::<usize>().unwrap() - 1) + strain
}

/// One card for each hand in turn, in the order of the lists.
fn in_turn(deal: &Value, seats: [&str; 4]) -> impl Iterator<Item = usize> {
    let hands = seats.map(|seat| list(&deal[seat]).iter().map(card).collect::<Vec<_>>());
    (0..52).map(move |i| hands[i % 4][i / 4])
}

pub fn hearts(data: &Value, situation: &Value) -> (Hearts, hearts::State) {
    let game = Hearts::new();
    let before = &data["carried_in"][text(&situation["carried_in"])];
    let mut carried = vec![before["hand_number"].as_i64().unwrap()];
    carried.extend(
        list(&before["scores"])
            .iter()
            .map(|score| score.as_i64().unwrap()),
    );
    let mut state = game.start(&carried).unwrap();
    deal(
        &game,
        &mut state,
        in_turn(
            &data["deals"][text(&situation["deal"])],
            ["0", "1", "2", "3"],
        ),
    );
    for action in list(&situation["actions"]) {
        let seat = seat(&action["seat"]);
        for picked in list(&action["pass"]) {
            act(&game, &mut state, seat, card(picked));
        }
        if !action["play"].is_null() {
            act(&game, &mut state, seat, card(&action["play"]));
        }
    }
    (game, state)
}

pub fn bridge(data: &Value, situation: &Value) -> (Bridge, bridge::State) {
    let game = Bridge::new();
    let before = &data["carried_in"][text(&situation["carried_in"])];
    assert_eq!(before["vulnerable"], "none");
    let dealer = i64::try_from(seat(&before["dealer"])).unwrap();
    let mut state = game
        .start(&[before["board"].as_i64().unwrap(), dealer, 0])
        .unwrap();
    deal(
        &game,
        &mut state,
        in_turn(
            &data["deals"][text(&situation["deal"])],
            ["N", "E", "S", "W"],
        ),
    );
    for action in list(&situation["actions"]) {
        let what = if action["call"].is_null() {
            card(&action["play"])
        } else {
            call(&action["call"])
        };
        act(&game, &mut state, seat(&action["seat"]), what);
    }
    (game, state)
}

fn parts(data: &Value, situation: &Value, viewer: usize) -> Parts {
    if situation["game"] == "hearts" {
        let (game, state) = hearts(data, situation);
        Parts::of(&game, &state, viewer)
    } else {
        let (game, state) = bridge(data, situation);
        Parts::of(&game, &state, viewer)
    }
}

fn numbers(cards: &[CardType]) -> Vec<usize> {
    cards.iter().map(|card| card.index()).collect()
}

/// `expected` is a list of cards, or the word "hidden" with a count beside it.
fn same_cards(seen: CardsSeen<'_>, expected: &Value, count: &Value) {
    let (shown, hidden) = if expected == "hidden" {
        (vec![], size(count))
    } else {
        (cards(expected), 0)
    };
    assert_eq!((numbers(seen.shown), seen.hidden), (shown, hidden));
}

fn compare(view: &SeatView, expected: &Value, kinds: &[&str]) {
    let (known, status) = (view.knowledge(), view.status());
    let viewer = seat(&expected["seat"]);
    assert_eq!(known.viewer(), Viewer::Seat(Seat::new(viewer)));
    let before = &expected["carried_in"];
    let number = if before["board"].is_null() {
        &before["hand_number"]
    } else {
        &before["board"]
    };
    assert_eq!(Some(known.carried_in()[0]), number.as_i64());
    for (score, seen) in list(&before["scores"]).iter().zip(&known.carried_in()[1..]) {
        assert_eq!(score.as_i64(), Some(*seen));
    }
    same_cards(
        known.place(Place::new(viewer)),
        &expected["own_cards"],
        &Value::Null,
    );
    let others = expected["cards_of_others"].as_object().unwrap();
    assert_eq!(others.len(), 3);
    for (other, held) in others {
        let seen = known.place(Place::new(seat_named(other)));
        assert_eq!(
            (numbers(seen.shown), seen.hidden),
            (cards(&held["shown"]), size(&held["hidden"]))
        );
    }

    let owing: Vec<usize> = status.owing().iter().map(Seat::index).collect();
    assert_eq!(
        owing,
        list(&expected["decides"])
            .iter()
            .map(seat)
            .collect::<Vec<_>>()
    );
    for (decides, from) in list(&expected["decides"])
        .iter()
        .zip(list(&expected["from_hand_of"]))
    {
        let place = status.plays_from(Seat::new(seat(decides)));
        assert_eq!(place, Some(Place::new(seat(from))));
    }
    assert_eq!(
        numbers(status.committed()),
        cards(&expected["own_choice_pending"])
    );

    let events = list(&expected["events"]);
    assert_eq!(known.events().len(), events.len());
    for (seen, expected) in known.events().zip(events) {
        let kind = match seen.head.kind {
            EventKind::Dealt => "dealt",
            EventKind::Named(i) => kinds[usize::from(i)],
        };
        assert_eq!(kind, text(&expected["event"]));
        let place = |name: &str| (!expected[name].is_null()).then(|| seat(&expected[name]));
        if let Some(to) = place("to") {
            assert_eq!(seen.head.to, Some(Place::new(to)));
        }
        if let Some(from) = place("from").filter(|_| kind != "call") {
            assert_eq!(seen.head.from, Some(Place::new(from)));
        }
        if let Some(by) = place("decided_by").or(place("from").filter(|_| kind != "dummy_shown")) {
            assert_eq!(seen.head.decided_by, Some(Seat::new(by)));
        }
        if kind == "call" {
            assert_eq!(seen.head.action.unwrap().index(), call(&expected["call"]));
        } else if kind == "play" {
            same_cards(
                seen.cards,
                &Value::Array(vec![expected["card"].clone()]),
                &Value::Null,
            );
        } else {
            same_cards(seen.cards, &expected["cards"], &expected["count"]);
        }
    }
}

#[test]
fn every_seat_sees_what_it_should() {
    let data = data();
    let cases = list(&data["cases"]);
    for case in cases {
        println!("{}: {}", text(&case["id"]), text(&case["title"]));
        let expected = &case["expected"];
        let seen = parts(&data, &case["state"], seat(&case["viewer"]));
        let kinds: &[&str] = match text(&case["state"]["game"]) {
            "hearts" => &["pass", "play"],
            _ => &["call", "play", "dummy_shown"],
        };
        compare(&seen.view, &expected["view"], kinds);
        assert_eq!(seen.mask, cards(&expected["mask"]));
        assert_eq!(
            seen.view.status().to_choose(),
            size(&expected["cards_to_choose"])
        );
    }
    assert_eq!(cases.len(), 11);
}

#[test]
fn views_differ_only_where_the_seat_learned_something_else() {
    let data = data();
    let (mut equal, mut different) = (0, 0);
    for case in list(&data["cases"]) {
        let viewer = seat(&case["viewer"]);
        let seen = parts(&data, &case["state"], viewer);
        for pair in list(&case["same"]) {
            println!("{}, same: {}", text(&case["id"]), text(&pair["why"]));
            let other = parts(&data, &pair["state"], viewer);
            let compared = list(&pair["must_be_byte_identical"]);
            assert!(!compared.is_empty());
            assert!(compared.iter().all(|part| seen.equals(&other, text(part))));
            equal += 1;
        }
        for pair in list(&case["different"]) {
            println!("{}, different: {}", text(&case["id"]), text(&pair["why"]));
            let other = parts(&data, &pair["state"], viewer);
            let compared = list(&pair["must_differ"]);
            assert!(!compared.is_empty());
            assert!(compared.iter().all(|part| !seen.equals(&other, text(part))));
            if !pair["expected_mask"].is_null() {
                assert_eq!(other.mask, cards(&pair["expected_mask"]));
            }
            different += 1;
        }
    }
    assert_eq!((equal, different), (24, 4));
}
