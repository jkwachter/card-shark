//! What a model receives in Kuhn and Leduc, in every state.

use std::collections::HashMap;

use cardshark_core::game::{check, Actor, Game, Node, Seat};
use cardshark_core::view::{Encoder, Field, Knowledge, Viewer};
use cardshark_games::small_poker::{kuhn, leduc, SmallPoker, SmallPokerEncoder};

use super::views::known;
use super::{game, numbers, play, three, view, walk, Step};

/// The spectator is 0, and the seats follow.
fn viewer(number: usize) -> Viewer {
    let seat = number.checked_sub(1).map(Seat::new);
    seat.map_or(Viewer::Public, Viewer::Seat)
}

/// An observation that is written by the names of its fields.
struct ByName<'a> {
    fields: &'a [Field],
    numbers: Vec<f32>,
}

impl ByName<'_> {
    fn set(&mut self, name: &str, at: &[usize], number: f32) {
        let before = self.fields.iter().take_while(|field| field.name != name);
        let start: usize = before.map(Field::size).sum();
        let field = self.fields.iter().find(|field| field.name == name).unwrap();
        assert_eq!(field.shape.len(), at.len());
        let place = at.iter().zip(&field.shape).fold(0, |place, (i, size)| {
            assert!(i < size);
            place * size + i
        });
        self.numbers[start + place] = number;
    }
}

/// What the observation must say, worked out from the actions alone. `raises`
/// holds how much a bet adds in each round, and `most` what a seat can pay. The
/// seats in `shown` have shown their cards.
fn expected(
    fields: &[Field],
    path: &[Step],
    viewer: Viewer,
    raises: &[f32],
    most: f32,
    seats: usize,
    shown: &[usize],
) -> Vec<f32> {
    let numbers = vec![0.0; fields.iter().map(Field::size).sum()];
    let mut out = ByName { fields, numbers };
    let mut own = 0;
    if let Viewer::Seat(seat) = viewer {
        own = seat.index();
        out.set("position", &[own], 1.0);
        out.set("own card", &[path[own].1.index()], 1.0);
    }
    for &seat in shown {
        let card = path[seat].1.index();
        match (seat + seats - own) % seats {
            0 => out.set("own card", &[card], 1.0),
            _ if seats == 2 => out.set("other card", &[card], 1.0),
            after => out.set("other card", &[after - 1, card], 1.0),
        }
    }
    let (mut paid, mut round, mut made) = (vec![1.0; seats], 0, 0);
    for &(by, action) in &path[seats..] {
        let Actor::Seat(seat) = by else {
            out.set("open card", &[action.index()], 1.0);
            (round, made) = (1, 0);
            continue;
        };
        let most: f32 = paid.iter().copied().fold(0.0, f32::max);
        match action.index() {
            2 => paid[seat.index()] = most,                     // call
            3 | 4 => paid[seat.index()] = most + raises[round], // bet, raise
            _ => {}
        }
        out.set("moves", &[round, made, action.index()], 1.0);
        made += 1;
    }
    for after in 0..seats {
        out.set("chips paid", &[after], paid[(own + after) % seats] / most);
    }
    out.numbers
}

/// In every state, for every seat and a spectator: no number depends on a card
/// that this viewer cannot see. After the hands are dealt, each field says what
/// the actions say, and two observations are equal exactly if the keys are.
#[test]
fn every_field_is_right_in_every_state() {
    for (game, raises, most, keys) in [
        (game(kuhn()), &[1.0][..], 2.0, 12),
        (game(leduc()), &[2.0, 4.0], 13.0, 936),
        (three(), &[1.0], 2.0, 48),
    ] {
        let seats = game.seats();
        let encoder = SmallPokerEncoder::new(&game);
        let mut out = vec![9.0; encoder.shape()[0]];
        let (mut by_key, mut by_numbers) = (HashMap::new(), HashMap::new());
        let (mut to_decide, mut by_known) = (HashMap::new(), HashMap::new());
        let mut start = game.start(&[]).unwrap();
        walk(&game, &mut start, &mut vec![], &mut |state, path| {
            let node = game.node(state);
            // The cards of the seats as a spectator knows them.
            let open = known(Viewer::Public, path, node == Node::Terminal, seats);
            let shown = (0..seats).filter(|&seat| open.get(seat).is_some_and(Option::is_some));
            let shown: Vec<_> = shown.collect();
            for viewer in (0..=seats).map(viewer) {
                let seen = view(&game, state, viewer);
                out.fill(0.5); // and then nothing of it may stay
                encoder.encode(&game, seen.knowledge(), &mut out);
                let bits: Vec<u32> = out.iter().map(|number| number.to_bits()).collect();
                let may_know = (viewer, known(viewer, path, node == Node::Terminal, seats));
                let first = by_known.entry(may_know).or_insert_with(|| bits.clone());
                assert_eq!(
                    *first, bits,
                    "{viewer:?} is told a hidden card in {state:?}"
                );
                if path.len() < seats {
                    continue;
                }
                let fields = encoder.fields();
                let wanted = expected(fields, path, viewer, raises, most, seats, &shown);
                assert_eq!(out, wanted, "{viewer:?} in {state:?}");

                let key = seen.knowledge().key();
                let first = by_key.entry(key.clone()).or_insert_with(|| bits.clone());
                assert_eq!(*first, bits, "one key, two observations");
                let first = by_numbers.entry(bits).or_insert_with(|| key.clone());
                assert_eq!(*first, key, "one observation, two keys in {state:?}");
                if let (Node::Decision(seats), Viewer::Seat(seat)) = (node, viewer) {
                    if seats.contains(seat) {
                        to_decide.insert(key, ());
                    }
                }
            }
        });
        assert_eq!(to_decide.len(), keys);
    }
}

/// If this fails, models that were trained before read the wrong numbers: write
/// a new encoder with the next version beside this one.
#[test]
fn version_1_stays_as_it_is() {
    let layout = |game: SmallPoker| {
        let encoder = SmallPokerEncoder::new(&game);
        assert_eq!(encoder.version(), 1);
        let fields = encoder.fields().iter();
        let fields: Vec<_> = fields
            .map(|f| format!("{} {:?}", f.name, f.shape))
            .collect();
        (encoder.shape().to_vec(), fields.join(", "))
    };
    let start = "position [2], own card [3], other card [3], chips paid [2], moves [1, 3, 5]";
    assert_eq!(layout(game(kuhn())), (vec![25], start.into()));
    let start = "position [2], own card [6], other card [6], chips paid [2], moves [2, 4, 5], open card [6]";
    assert_eq!(layout(game(leduc())), (vec![62], start.into()));
    let start = "position [3], own card [4], other card [2, 4], chips paid [3], moves [1, 5, 5]";
    assert_eq!(layout(three()), (vec![43], start.into()));

    let observation = |game: SmallPoker, deal, viewer| {
        let encoder = SmallPokerEncoder::new(&game);
        let mut out = vec![9.0; encoder.shape()[0]];
        let seen = view(&game, &play(&game, deal), viewer);
        encoder.encode(&game, seen.knowledge(), &mut out);
        out
    };
    #[rustfmt::skip]
    let expected = [
        0., 1., // seat 1
        0., 1., 0., 0., 0., 0., // jack of spades
        0., 0., 0., 0., 0., 0., // hidden
        5. / 13., 9. / 13.,
        0., 1., 0., 0., 0., /**/ 0., 0., 0., 1., 0., // check, bet
        0., 0., 0., 0., 1., /**/ 0., 0., 1., 0., 0., // raise, call
        0., 0., 0., 1., 0., /**/ 0., 0., 0., 0., 0., // bet
        0., 0., 0., 0., 0., /**/ 0., 0., 0., 0., 0.,
        0., 0., 0., 1., 0., 0., // queen of spades
    ];
    let deal = "Kh Js check bet raise call Qs bet";
    assert_eq!(observation(game(leduc()), deal, viewer(2)), expected);

    #[rustfmt::skip]
    let expected = [
        0., 0., // a spectator has no position
        0., 0., 1., // king of seat 0
        1., 0., 0., // jack of seat 1
        1., 1., // both have paid the most, 2 chips
        0., 1., 0., 0., 0., /**/ 0., 0., 0., 1., 0., /**/ 0., 0., 1., 0., 0., // check, bet, call
    ];
    let seen = observation(game(kuhn()), "K J check bet call", viewer(0));
    assert_eq!(seen, expected);

    #[rustfmt::skip]
    let expected = [
        0., 1., 0., // seat 1
        0., 0., 1., 0., // king
        0., 0., 0., 0., // the ace that seat 2 has folded stays hidden
        0., 1., 0., 0., // queen of seat 0
        1., 1. / 2., 1., // seats 1, 2, 0
        0., 1., 0., 0., 0., /**/ 0., 0., 0., 1., 0., // check, bet
        1., 0., 0., 0., 0., /**/ 0., 0., 1., 0., 0., // fold, call
        0., 0., 0., 0., 0.,
    ];
    let seen = observation(three(), "Q K A check bet fold call", viewer(2));
    assert_eq!(seen, expected);
}

/// The real encoder with a fault: where it writes 0 into one field, the old
/// number stays. Or it does not name its fields.
struct Spoiled {
    real: SmallPokerEncoder,
    stays: Option<usize>,
}

impl Encoder<SmallPoker> for Spoiled {
    fn version(&self) -> u32 {
        0
    }
    fn shape(&self) -> &[usize] {
        self.real.shape()
    }
    fn fields(&self) -> &[Field] {
        self.stays.map_or(&[], |_| self.real.fields())
    }
    fn encode(&self, game: &SmallPoker, known: &Knowledge, out: &mut [f32]) {
        let mut old = out.to_vec();
        self.real.encode(game, known, out);
        let parts = Field::split(self.fields(), out).zip(Field::split(self.fields(), &mut old));
        for (new, old) in parts
            .skip(self.stays.unwrap_or(0))
            .take(1)
            .flat_map(|(a, b)| a.iter_mut().zip(b))
        {
            if *new == 0.0 {
                *new = *old;
            }
        }
    }
}

#[test]
fn no_number_of_another_seat_stays() {
    for game in [game(kuhn()), game(leduc()), three()] {
        let choose = &mut numbers(3);
        let encoder = SmallPokerEncoder::new(&game);
        for _ in 0..100 {
            let passed = check::encoder_is_sound(&game, &encoder, &[], choose);
            assert_eq!(passed, Ok(()));
        }
        let mut found = |stays| {
            let real = encoder.clone();
            let spoiled = Spoiled { real, stays };
            let found = check::encoder_is_sound(&game, &spoiled, &[], choose);
            found.unwrap_err().to_string()
        };
        assert!(found(None).contains("the fields have 0 numbers"));
        // The chips are never 0, so nothing old can stay there.
        for (i, field) in encoder.fields().iter().enumerate().filter(|(i, _)| *i != 3) {
            let found = found(Some(i));
            assert!(found.contains(&format!("{:?}", field.name)), "{found}");
        }
    }
}
