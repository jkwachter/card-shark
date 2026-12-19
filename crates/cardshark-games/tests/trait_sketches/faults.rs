//! The checks of `cardshark_core::game::check` pass for sound games, and each
//! finds the mistake it is there for.

use cardshark_core::game::check::{self, Fault};
use cardshark_core::game::{Action, Game, Seat};
use cardshark_core::view::{SeatView, Viewer};
use std::panic::{catch_unwind, AssertUnwindSafe};

use crate::bridge::Bridge;
use crate::equal_cards::{EqualCards, Mistake};
use crate::hearts::Hearts;
use crate::{deal, numbers, view_of};

#[test]
fn sound_games_pass_every_check() {
    let choose = &mut numbers(1);
    assert_eq!(
        check::all(&EqualCards::new(None), &[7], 200, choose),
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
    type Check = fn(&EqualCards, &mut dyn FnMut(usize) -> usize) -> Result<(), Fault>;
    let carried: Check = |game, _| check::carried_in_is_shown(game, &[7]);
    let mask: Check = |game, choose| check::mask_equals_rules(game, &[7], choose);
    let lost: Check = |game, choose| check::no_card_is_lost(game, &[7], choose);
    let order: Check = |game, choose| check::dealt_order_is_hidden(game, &[7], choose);
    let key: Check = |game, choose| check::key_holds_everything(game, &[7], choose);
    let shown: Check = |game, choose| check::only_reported_cards_are_shown(game, &[7], choose);
    let sound: Check = |game, choose| check::weights_and_returns_are_sound(game, &[7], choose);
    for (mistake, check, message) in [
        (
            Mistake::WaveForEachCard,
            order,
            "in which order the cards of a hand were dealt",
        ),
        (
            Mistake::FirstCardInFact,
            order,
            "in which order the cards of a hand were dealt",
        ),
        (Mistake::HandAsSet, lost, "cards in the places, a spectator"),
        (
            Mistake::StockNeverShrinks,
            lost,
            "cards lie in all places; the deck has 43",
        ),
        (
            Mistake::CarriedInNotShown,
            carried,
            "sees [0], but the deal started from [7]",
        ),
        (Mistake::StartsFromAnything, carried, "one number too many"),
        (Mistake::MaskTooWide, mask, "but the view says so"),
        (Mistake::MaskTooNarrow, mask, "but the view does not say so"),
        (
            Mistake::RefusalChangesState,
            mask,
            "was refused and still changed the state",
        ),
        (Mistake::UndoForgetsTurn, mask, "does not restore the state"),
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
        let game = EqualCards::new(Some(mistake));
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

/// Views are used again, also after a game panicked while it filled one.
#[test]
fn a_panic_leaves_no_cards_in_a_view() {
    let (sound, broken) = (
        EqualCards::new(None),
        EqualCards::new(Some(Mistake::PanicsInView)),
    );
    let mut state = sound.start(&[7]).unwrap();
    deal(&sound, &mut state, [0, 1, 5, 2, 5, 3]);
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
    let game = EqualCards::new(None);
    let views = [[0, 1, 5, 2, 5, 3], [5, 3, 0, 2, 5, 1]].map(|cards| {
        let mut state = cardshark_core::game::Game::start(&game, &[7]).unwrap();
        deal(&game, &mut state, cards);
        view_of(
            &game,
            &state,
            Viewer::Seat(cardshark_core::game::Seat::new(0)),
        )
    });
    let shown = |view: &cardshark_core::view::SeatView| {
        let place = view.knowledge().places().next().unwrap().shown.to_vec();
        let event = view
            .knowledge()
            .events()
            .next()
            .unwrap()
            .cards
            .shown
            .to_vec();
        assert_eq!(place, event);
        place
            .into_iter()
            .map(|card| Action::card(card).index())
            .collect::<Vec<_>>()
    };
    assert_eq!(shown(&views[0]), [0, 5, 5]);
    assert_eq!(views[0], views[1]);
    assert_eq!(views[0].knowledge().key(), views[1].knowledge().key());
}
