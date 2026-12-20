use crate::cards::{CardType, Deck, Label};
use crate::game::{Action, Place, Seat};
use crate::view::{Cards, EventHead, EventKind, Knowledge, SeatView, Viewer};

/// Reads a key back, written from the description of `write_key` alone. Numbers
/// and not names, so that it shares nothing with the writer.
mod by_the_text {
    #[derive(Debug, PartialEq)]
    pub struct Cards {
        pub hidden: usize,
        pub shown: Vec<usize>,
    }

    #[derive(Debug, PartialEq)]
    pub struct Event {
        /// Kind, seat, from and to; 0 for nothing, otherwise the number plus 1.
        pub head: [usize; 4],
        pub action: Option<usize>,
        pub cards: Cards,
    }

    #[derive(Debug, PartialEq)]
    pub struct Content {
        pub viewer: usize,
        pub carried_in: Vec<i64>,
        pub picks: Cards,
        pub events: Vec<Event>,
    }

    struct Reader<'a>(&'a [u8]);

    impl Reader<'_> {
        fn bytes<const N: usize>(&mut self) -> [u8; N] {
            let (bytes, rest) = self.0.split_first_chunk().expect("the key is too short");
            self.0 = rest;
            *bytes
        }
        fn one(&mut self) -> usize {
            self.bytes::<1>()[0].into()
        }
        fn two(&mut self) -> usize {
            self.one() + 256 * self.one()
        }
        fn cards(&mut self) -> Cards {
            let (hidden, shown) = (self.two(), self.two());
            let shown = (0..shown).map(|_| self.two()).collect();
            Cards { hidden, shown }
        }
        fn event(&mut self) -> Event {
            Event {
                head: std::array::from_fn(|_| self.one()),
                action: self.two().checked_sub(1),
                cards: self.cards(),
            }
        }
    }

    pub fn read(key: &[u8]) -> Content {
        let mut key = Reader(key);
        assert_eq!(key.one(), 1, "version");
        let content = Content {
            viewer: key.one(),
            carried_in: (0..key.two())
                .map(|_| i64::from_le_bytes(key.bytes()))
                .collect(),
            picks: key.cards(),
            events: (0..key.two()).map(|_| key.event()).collect(),
        };
        assert!(key.0.is_empty(), "{} bytes are left over", key.0.len());
        content
    }
}

fn cards() -> Vec<CardType> {
    let mut deck = Deck::builder("test", 1);
    for i in 0..300 {
        deck.card(
            Label::new(format!("card {i}"), format!("{i}"), format!("{i}")),
            2,
            &[],
        );
    }
    deck.build().unwrap().card_types().collect()
}

fn knowledge(viewer: Viewer, carried_in: &[i64], picks: &[CardType]) -> Knowledge {
    Knowledge {
        viewer,
        carried_in: carried_in.to_vec(),
        picks: picks.to_vec(),
        ..SeatView::new().knowledge
    }
}

fn add(known: &mut Knowledge, head: EventHead, shown: &[CardType], hidden: usize) {
    let from = known.event_cards.len();
    known.event_cards.extend_from_slice(shown);
    let to = known.event_cards.len();
    known.events.push((head, Cards { from, to, hidden }));
}

/// The key must hold everything that the accessors of `Knowledge` show, apart
/// from places and facts.
fn assert_read_back(known: &Knowledge) {
    let plus_1 = |number: Option<usize>| number.map_or(0, |number| number + 1);
    let numbers = |cards: &[CardType]| cards.iter().map(|card| card.index()).collect();
    let events = known.events().map(|event| by_the_text::Event {
        head: [
            match event.head.kind {
                EventKind::Dealt => 0,
                EventKind::Named(kind) => usize::from(kind) + 1,
            },
            plus_1(event.head.decided_by.map(Seat::index)),
            plus_1(event.head.from.map(Place::index)),
            plus_1(event.head.to.map(Place::index)),
        ],
        action: event.head.action.map(Action::index),
        cards: by_the_text::Cards {
            hidden: event.cards.hidden,
            shown: numbers(event.cards.shown),
        },
    });
    let expected = by_the_text::Content {
        viewer: match known.viewer() {
            Viewer::Public => 0,
            Viewer::Seat(seat) => seat.index() + 1,
        },
        carried_in: known.carried_in().to_vec(),
        picks: by_the_text::Cards {
            hidden: 0,
            shown: numbers(known.picks()),
        },
        events: events.collect(),
    };
    assert!(by_the_text::read(&known.key()) == expected, "{known:?}");
}

/// What can be read back is in the key, so two different contents never share
/// one. Every field takes its smallest and largest number and is left out.
#[test]
fn every_key_can_be_read_back() {
    let deck = cards();
    let lists = [&[][..], &deck[..1], &[deck[7], deck[7], deck[299]]];
    let mut heads = vec![];
    for kind in [EventKind::Dealt, EventKind::Named(0), EventKind::Named(254)] {
        for decided_by in [None, Some(0), Some(31)] {
            for from in [None, Some(0), Some(254)] {
                for to in [None, Some(0), Some(254)] {
                    for action in [None, Some(0), Some(255), Some(65_534)] {
                        heads.push(EventHead {
                            kind,
                            decided_by: decided_by.map(Seat::new),
                            from: from.map(Place::new),
                            to: to.map(Place::new),
                            action: action.map(Action::new),
                        });
                    }
                }
            }
        }
    }
    let viewers = [None, Some(0), Some(31)]
        .map(|seat| seat.map_or(Viewer::Public, |i| Viewer::Seat(Seat::new(i))));
    for viewer in viewers {
        for carried_in in [&[][..], &[0], &[i64::MIN, -1, i64::MAX]] {
            for picks in lists {
                let mut known = knowledge(viewer, carried_in, picks);
                assert_read_back(&known);
                for &head in &heads {
                    for shown in lists {
                        for hidden in [0, 1, 300] {
                            add(&mut known, head, shown, hidden);
                        }
                    }
                }
                assert_read_back(&known);
            }
        }
    }
}

/// If this fails, stored keys no longer fit: the format needs a new version.
#[test]
fn version_1_stays_as_it_is() {
    let deck = cards();
    let mut known = knowledge(Viewer::Seat(Seat::new(1)), &[-2, 300], &deck[4..6]);
    let hand = EventHead {
        to: Some(Place::new(1)),
        ..EventHead::new(EventKind::Dealt)
    };
    let play = EventHead {
        kind: EventKind::Named(3),
        decided_by: Some(Seat::new(0)),
        from: Some(Place::new(0)),
        to: Some(Place::new(5)),
        action: Some(Action::new(0)),
    };
    add(&mut known, hand, &deck[258..259], 2);
    add(&mut known, play, &[], 1);
    #[rustfmt::skip]
    let expected = [
        1, 2, // version 1, seat 1
        2, 0, // two numbers were carried in
        254, 255, 255, 255, 255, 255, 255, 255, 44, 1, 0, 0, 0, 0, 0, 0,
        0, 0, 2, 0, 4, 0, 5, 0, // the picks: none hidden, cards 4 and 5
        2, 0, // two events
        0, 0, 0, 2, 0, 0, // dealt to place 1
        2, 0, 1, 0, 2, 1, // two hidden, one shown: card 258
        4, 1, 1, 6, 1, 0, // kind 3, seat 0, from place 0 to 5, action 0
        1, 0, 0, 0, // one hidden
    ];
    assert_eq!(known.key(), expected);
    let mut buffer = vec![9];
    known.write_key(&mut buffer);
    assert_eq!((buffer[0], &buffer[1..]), (9, &expected[..]), "appended");
}

/// One more than fits must stop: cut off, it would look like another number.
#[test]
#[should_panic = "at most 254"]
fn a_kind_that_does_not_fit_stops() {
    let mut known = knowledge(Viewer::Public, &[], &[]);
    add(&mut known, EventHead::new(EventKind::Named(255)), &[], 0);
    known.key();
}

#[test]
#[should_panic = "at most 65,535"]
fn a_count_that_does_not_fit_stops() {
    let mut known = knowledge(Viewer::Public, &[], &[]);
    add(&mut known, EventHead::new(EventKind::Dealt), &[], 65_536);
    known.key();
}
