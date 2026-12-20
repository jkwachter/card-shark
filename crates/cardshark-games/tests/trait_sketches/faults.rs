//! The checks of `cardshark_core::game::check` pass for sound games, and each
//! finds the mistake it is there for.

use cardshark_core::game::check::{self, Fault};
use cardshark_core::game::{apply_checked, Action, Actor, Game, Place, Seat};
use cardshark_core::view::{SeatView, Viewer};
use std::panic::{catch_unwind, AssertUnwindSafe};

use super::bridge::Bridge;
use super::fools_tricks::{FoolsTricks, Mistake};
use super::hearts::Hearts;
use super::{deal, numbers, view_of};

#[test]
fn sound_games_pass_every_check() {
    let choose = &mut numbers(1);
    assert_eq!(
        check::all(&FoolsTricks::new(None), &[], 200, choose),
        Ok(())
    );
    for hand in 1..=4 {
        assert_eq!(
            check::all(&Hearts::new(), &[hand, 5, 0, 21, 0], 5, choose),
            Ok(())
        );
    }
    for dealer in 0..4 {
        assert_eq!(
            check::all(&Bridge::new(), &[1, dealer, 0], 5, choose),
            Ok(())
        );
    }
}

#[test]
fn each_check_finds_its_mistakes() {
    type Check = fn(&FoolsTricks, &mut dyn FnMut(usize) -> usize) -> Result<(), Fault>;
    let carried: Check = |game, _| check::carried_in_is_shown(game, &[]);
    let mask: Check = |game, choose| check::mask_equals_rules(game, &[], choose);
    let lost: Check = |game, choose| check::no_card_is_lost(game, &[], choose);
    let order: Check = |game, choose| check::dealt_order_is_hidden(game, &[], choose);
    let key: Check = |game, choose| check::key_holds_everything(game, &[], choose);
    let shown: Check = |game, choose| check::only_reported_cards_are_shown(game, &[], choose);
    let sound: Check = |game, choose| check::weights_and_returns_are_sound(game, &[], choose);
    for (mistake, check, message) in [
        (
            Mistake::WaveForEachCard,
            order,
            "in which order the cards of a hand were dealt",
        ),
        (
            Mistake::FirstCardInAction,
            order,
            "in which order the cards of a hand were dealt",
        ),
        (
            Mistake::HandShownAsSet,
            lost,
            "cards in the places, a spectator",
        ),
        (
            Mistake::HandsAreSets,
            lost,
            "cards lie in all places; the deck has 43",
        ),
        (
            Mistake::StockNeverShrinks,
            lost,
            "cards lie in all places; the deck has 43",
        ),
        (Mistake::StartsFromAnything, carried, "one number too many"),
        (Mistake::MaskTooWide, mask, "but the view says so"),
        (Mistake::MaskTooNarrow, mask, "but the view does not say so"),
        (
            Mistake::RefusalChangesState,
            mask,
            "was refused and still changed the state",
        ),
        (Mistake::UndoForgetsPlay, mask, "does not restore the state"),
        (Mistake::DealNotReported, key, "no event reports: hand 0"),
        (Mistake::PlayReportedHidden, key, "no event reports: "),
        (Mistake::SeatSeesOtherHand, shown, "dealt to somebody else"),
        (
            Mistake::SpectatorSeesHands,
            shown,
            "is shown to a spectator, but not",
        ),
        (Mistake::WeightOfOne, sound, "but these cards are left"),
        (Mistake::ReturnsAddUp, sound, "the returns keep or add"),
    ] {
        let game = FoolsTricks::new(Some(mistake));
        let choose = &mut numbers(2);
        let found = (0..100).find_map(|_| check(&game, choose).err());
        let found = found
            .unwrap_or_else(|| panic!("{mistake:?} was not found"))
            .to_string();
        assert!(
            found.contains(message),
            "{mistake:?} was reported as: {found}"
        );
    }
}

/// One game is enough, and `all` runs every check.
#[test]
fn one_game_finds_each_mistake() {
    let types = FoolsTricks::new(None).action_count();
    let seat = |seat| Actor::Seat(Seat::new(seat));
    let refused = "but the view does not say so";
    for (mistake, message) in [
        (Mistake::StartsFromAnything, "one number too many"),
        (Mistake::UndoForgetsPlay, "does not restore the state"),
        (Mistake::StockNeverShrinks, "the deck has 43"),
        (Mistake::OrderShownToSpectator, "Public can tell in which"),
        (Mistake::DealNotReported, "no event reports: hand 0"),
        (Mistake::TurnedCardFaceDown, "\"crown of moons\" is shown"),
        (Mistake::OneCardTooMany, "cards dealt, a spectator"),
        (Mistake::WeightOfOne, "but these cards are left"),
        (Mistake::Accepts(Actor::Chance, 0), refused),
        (Mistake::Accepts(Actor::Chance, types), refused),
        (Mistake::Accepts(Actor::Chance, types - 1), refused),
        (Mistake::Accepts(seat(0), 0), refused),
        (Mistake::Accepts(seat(0), types), refused),
        (Mistake::Accepts(seat(3), 1), refused),
        (Mistake::PlaysOn, refused),
        (Mistake::RefusalNamesSeat0, "names Illegal"),
    ] {
        let found = check::all(&FoolsTricks::new(Some(mistake)), &[], 1, &mut numbers(2));
        let found = found.map_or_else(|found| found.to_string(), |()| "nothing".into());
        assert!(
            found.contains(message),
            "{mistake:?} was reported as: {found}"
        );
    }
}

/// Otherwise a card would be shown in another hand, or a number under another
/// name.
#[test]
fn a_view_with_wrong_lists_stops() {
    for (mistake, message) in [
        (Mistake::PlacesSwapped, "places come in order"),
        (Mistake::PlaceLeftOut, "places in the view"),
        (Mistake::FactLeftOut, "facts in the view"),
        (Mistake::NumberTooMany, "carried-in numbers in the view"),
    ] {
        let game = FoolsTricks::new(Some(mistake));
        let state = game.start(&[]).unwrap();
        let found = catch_unwind(AssertUnwindSafe(|| view_of(&game, &state, Viewer::Public)));
        let found = found.expect_err("the view must stop");
        let found = found.downcast::<String>().unwrap();
        assert!(found.contains(message), "{mistake:?}: {found}");
    }
}

#[test]
fn a_deal_of_no_cards_is_no_event() {
    let game = FoolsTricks::new(Some(Mistake::DealsNothing));
    let view = view_of(&game, &game.start(&[]).unwrap(), Viewer::Public);
    assert_eq!(view.knowledge().events().len(), 0);
}

/// A client can send any number. The rules must answer, not stop the program.
#[test]
fn an_unknown_seat_or_action_is_refused_in_words() {
    let game = FoolsTricks::new(None);
    let mut state = game.start(&[]).unwrap();
    let types = game.action_count();
    let refused = |state: &mut _, by, action| {
        let error = apply_checked(&game, state, by, Action::new(action));
        error.expect_err("this must not be possible").legal.len()
    };
    let seat = |seat| Actor::Seat(Seat::new(seat));
    deal(&game, &mut state, TWO_ORDERS[0]);
    // Both copies of type 5 are gone.
    assert!(refused(&mut state, Actor::Chance, 5) > 1);
    deal(&game, &mut state, [10]);
    assert_eq!(refused(&mut state, seat(0), types), 3);
    assert_eq!(refused(&mut state, seat(3), 1), 0);
    assert_eq!(refused(&mut state, Actor::Chance, 5), 0);
}

/// The public lead changes the key at the same moment, so only the rule that
/// every shown card was reported finds this.
#[test]
fn a_dummy_that_no_event_shows_is_found() {
    let mut game = Bridge::new();
    game.dummy_is_silent = true;
    let found = check::all(&game, &[1, 0, 0], 20, &mut numbers(2)).unwrap_err();
    assert!(
        found.to_string().contains("and no event reports it"),
        "{found}"
    );
}

/// Fool's Tricks carries nothing into a deal, so this one is planted in Bridge.
#[test]
fn a_carried_in_number_that_is_not_shown_is_found() {
    let mut game = Bridge::new();
    game.carried_in_is_silent = true;
    let found = check::carried_in_is_shown(&game, &[1, 0, 0]).unwrap_err();
    let message = "sees [0, 0, 0], but the deal started from [1, 0, 0]";
    assert!(found.to_string().contains(message), "{found}");
}

/// Seat 0 gets the card types 0, 5, 5 and 6, in two different orders.
const TWO_ORDERS: [[usize; 12]; 2] = [
    [0, 1, 2, 5, 3, 7, 6, 8, 9, 5, 4, 10],
    [5, 1, 2, 6, 3, 7, 5, 8, 9, 0, 4, 10],
];

/// Views are used again, also after a game panicked while it filled one.
#[test]
fn a_panic_leaves_no_cards_in_a_view() {
    let (sound, broken) = (
        FoolsTricks::new(None),
        FoolsTricks::new(Some(Mistake::PanicsInView)),
    );
    let mut state = sound.start(&[]).unwrap();
    deal(&sound, &mut state, TWO_ORDERS[0]);
    let mut view = SeatView::new();
    let fill = || view.fill(&broken, &state, Viewer::Seat(Seat::new(0)));
    assert!(catch_unwind(AssertUnwindSafe(fill)).is_err());
    let other = Viewer::Seat(Seat::new(1));
    view.fill(&sound, &state, other);
    assert_eq!(view, view_of(&sound, &state, other));
}

/// The case that a game with one card in each hand never shows.
#[test]
fn equal_cards_in_a_hand_stay_two_cards() {
    let game = FoolsTricks::new(None);
    let views = TWO_ORDERS.map(|cards| {
        let mut state = game.start(&[]).unwrap();
        deal(&game, &mut state, cards);
        view_of(&game, &state, Viewer::Seat(Seat::new(0)))
    });
    let known = views[0].knowledge();
    let event = known.events().next().unwrap();
    for cards in [known.place(Place::new(0)), event.cards] {
        let shown: Vec<_> = cards.shown.iter().map(|card| card.index()).collect();
        assert_eq!(shown, [0, 5, 5, 6]);
    }
    assert_eq!(views[0], views[1]);
    assert_eq!(known.key(), views[1].knowledge().key());
}
