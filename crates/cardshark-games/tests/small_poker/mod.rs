//! Kuhn poker and Leduc hold'em, played completely.

mod encoder;
mod views;

use std::collections::{BTreeSet, HashMap, HashSet};

use cardshark_core::game::{check, Action, Actor, Game, Mask, Node, Seat};
use cardshark_core::variant::{Schema, Value, Variant};
use cardshark_core::view::{SeatView, Viewer};
use cardshark_games::small_poker::{kuhn, leduc, metadata, SmallPoker, State};

fn game(schema: &Schema) -> SmallPoker {
    SmallPoker::new(&schema.default_variant())
}

/// The game of Szafron et al. (2013), with a jack, a queen, a king and an ace.
pub fn kuhn_for_three() -> Variant {
    let changes = [("players", Value::Number(3)), ("ranks", Value::Number(4))];
    kuhn().variant(&changes).unwrap()
}

fn three() -> SmallPoker {
    SmallPoker::new(&kuhn_for_three())
}

/// Whole numbers below n that look random (SplitMix64). Good enough for tests.
fn numbers(mut seed: u64) -> impl FnMut(usize) -> usize {
    move |n| {
        seed = seed.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = seed;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        usize::try_from((z ^ (z >> 31)) % u64::try_from(n).unwrap()).unwrap()
    }
}

#[test]
fn all_games_pass_every_check() {
    for game in [game(kuhn()), game(leduc()), three()] {
        let passed = check::all(&game, &[], 1_000, &mut numbers(1));
        assert_eq!(passed, Ok(()));
    }
}

type Step = (Actor, Action);

/// Visits every state of the game, with undo, and gives the actions that led
/// there.
fn walk<G: Game>(
    game: &G,
    state: &mut G::State,
    path: &mut Vec<Step>,
    visit: &mut dyn FnMut(&G::State, &[Step]),
) {
    visit(state, path);
    let mut actions = Vec::new();
    let by = match game.node(state) {
        Node::Terminal => return,
        Node::Chance => {
            game.outcomes(state, |action, _| actions.push(action));
            Actor::Chance
        }
        Node::Decision(seats) => {
            let seat = seats.iter().next().unwrap();
            actions.extend(legal(game, state, seat).iter());
            Actor::Seat(seat)
        }
    };
    for action in actions {
        let undo = game.apply(state, by, action).ok().unwrap();
        path.push((by, action));
        walk(game, state, path, visit);
        path.pop();
        game.undo(state, undo);
    }
}

fn view<G: Game>(game: &G, state: &G::State, viewer: Viewer) -> SeatView {
    let mut view = SeatView::new();
    view.fill(game, state, viewer);
    view
}

fn legal<G: Game>(game: &G, state: &G::State, seat: Seat) -> Mask {
    let mut mask = Mask::new();
    let view = view(game, state, Viewer::Seat(seat));
    cardshark_core::game::legal_actions(game, &view, &mut mask);
    mask
}

/// The numbers of nodes of the game trees, counted before from the rules, and
/// the metadata against everything that can happen.
///
/// Three players: 24 ways to deal, 1 + 4 + 12 chance nodes. A deal has 12
/// decisions, three before a bet and three after each of the three possible
/// bets, and 13 ends: no bet, or 4 ways to answer each bet. Each of 4 cards is
/// held in 12 situations (Szafron et al., table 1).
#[test]
fn the_whole_tree_has_the_right_size_and_stays_within_the_metadata() {
    for (variant, chance, decision, terminal, keys) in [
        (kuhn().default_variant(), 4, 24, 30, 12),
        (leduc().default_variant(), 157, 3_780, 5_520, 936),
        (kuhn_for_three(), 17, 288, 312, 48),
    ] {
        let game = SmallPoker::new(&variant);
        let facts = metadata(&variant);
        let (mut counts, mut seen) = ([0; 3], HashSet::new());
        let mut returns = HashMap::new();
        let mut most_legal = 0;
        walk(
            &game,
            &mut game.start(&[]).unwrap(),
            &mut vec![],
            &mut |state, _| match game.node(state) {
                Node::Chance => counts[0] += 1,
                Node::Decision(seats) => {
                    counts[1] += 1;
                    let seat = seats.iter().next().unwrap();
                    most_legal = most_legal.max(legal(&game, state, seat).count());
                    let view = view(&game, state, Viewer::Seat(seat));
                    seen.insert(view.knowledge().key());
                }
                Node::Terminal => {
                    counts[2] += 1;
                    let mut out = vec![99; game.seats()];
                    game.returns(state, &mut out);
                    assert_eq!(out.iter().sum::<i64>(), 0, "{state:?}");
                    for (seat, won) in out.into_iter().enumerate() {
                        returns.entry(seat).or_insert(BTreeSet::new()).insert(won);
                    }
                }
            },
        );
        assert_eq!(counts, [chance, decision, terminal]);
        assert_eq!(seen.len(), keys);
        assert_eq!(most_legal, facts.most_legal_actions);
        assert_eq!(facts.return_bounds.len(), returns.len());
        for (seat, expected) in facts.return_bounds.iter().enumerate() {
            let bounds = [returns[&seat].first(), returns[&seat].last()];
            assert_eq!(bounds, [Some(expected.start()), Some(expected.end())]);
        }
    }
}

#[test]
fn every_action_has_a_name_of_its_own() {
    let name = |by, action| {
        let mut text = String::new();
        game(leduc()).action_name(by, Action::new(action), &mut text);
        text
    };
    let moves = (0..5).map(|action| name(Actor::Seat(Seat::new(0)), action));
    let moves: Vec<_> = moves.collect();
    assert_eq!(moves, ["fold", "check", "call", "bet", "raise"]);
    assert_eq!(name(Actor::Chance, 3), "queen of spades");
}

/// Plays a deal written as the codes of the cards and the names of the moves,
/// and returns the state. Every move must be legal for the seat whose turn it is.
fn play(game: &SmallPoker, deal: &str) -> State {
    let mut state = game.start(&[]).unwrap();
    for word in deal.split(' ') {
        let (by, action) = match game.node(&state) {
            Node::Decision(seats) => {
                let by = Actor::Seat(seats.iter().next().unwrap());
                let named = |action: &Action| {
                    let mut text = String::new();
                    game.action_name(by, *action, &mut text);
                    text == word
                };
                (by, (0..5).map(Action::new).find(named).unwrap())
            }
            _ => (
                Actor::Chance,
                Action::card(game.deck().parse(word).unwrap()),
            ),
        };
        assert!(
            game.apply(&mut state, by, action).is_ok(),
            "{word} in {deal}"
        );
    }
    state
}

/// Written by hand from the text of `Knowledge::write_key`. If this fails, keys
/// that somebody has stored for these games are no longer found.
#[test]
fn the_key_of_a_whole_deal_stays_as_it_is() {
    let game = game(leduc());
    let state = play(&game, "Jh Qs check check Ks bet call");
    let view = view(&game, &state, Viewer::Seat(Seat::new(0)));
    #[rustfmt::skip]
    let expected = [
        1, 1, 0, 0, 0, 0, 0, 0, // version 1, seat 0, nothing carried in or picked
        9, 0, // events: kind, seat, from, to, action; hidden and shown cards
        0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, // the own card, number 0
        0, 0, 0, 2, 0, 0, 1, 0, 0, 0, // the other card, hidden
        1, 1, 0, 0, 2, 0, 0, 0, 0, 0, // seat 0 checks, action 1
        1, 2, 0, 0, 2, 0, 0, 0, 0, 0,
        0, 0, 0, 4, 0, 0, 0, 0, 1, 0, 5, 0, // card 5 is laid open in place 3
        1, 1, 0, 0, 4, 0, 0, 0, 0, 0, // seat 0 bets, action 3
        1, 2, 0, 0, 3, 0, 0, 0, 0, 0, // seat 1 calls, action 2
        2, 0, 1, 0, 0, 0, 0, 0, 1, 0, 0, 0, // both cards are shown
        2, 0, 2, 0, 0, 0, 0, 0, 1, 0, 3, 0,
    ];
    assert_eq!(view.knowledge().key(), expected);
}

#[test]
#[should_panic(expected = "the deal is not over")]
fn an_unfinished_deal_has_no_result() {
    let game = game(kuhn());
    game.returns(&play(&game, "Q J check"), &mut [0; 2]);
}

#[test]
fn payoffs_follow_the_documented_rules() {
    let deals = [
        // Kuhn, p. 98: all five ways a deal can go, with both orders of cards.
        (kuhn(), "Q J check check", 1),
        (kuhn(), "Q K check check", -1),
        (kuhn(), "K J check bet fold", -1),
        (kuhn(), "K Q check bet call", 2),
        (kuhn(), "J Q check bet call", -2),
        (kuhn(), "J K bet fold", 1),
        (kuhn(), "K J bet call", 2),
        (kuhn(), "Q K bet call", -2),
        // Leduc. A fold costs what the player has paid.
        (leduc(), "Jh Ks bet fold", 1),
        (leduc(), "Kh Js bet raise fold", -3),
        (leduc(), "Kh Js check bet raise fold", 3),
        (leduc(), "Kh Js bet raise call Qh bet raise fold", -9),
        // A pair with the open card beats a higher card; otherwise the rank counts.
        (leduc(), "Jh Ks check check Js check check", 1),
        (leduc(), "Kh Qs bet call Qh bet call", -7),
        (leduc(), "Qh Js check bet call Kh check bet call", 7),
        (leduc(), "Qh Ks bet raise call Jh bet raise call", -13),
        // Suits do not count: equal ranks share the pot.
        (leduc(), "Qh Qs bet raise call Kh bet raise call", 0),
        (leduc(), "Ks Kh check check Js check bet call", 0),
    ];
    for (schema, deal, first) in deals {
        let game = game(schema);
        let state = play(&game, deal);
        assert_eq!(game.node(&state), Node::Terminal, "{deal}");
        let mut returns = [99; 2];
        game.returns(&state, &mut returns);
        assert_eq!(returns, [first, -first], "{deal}");
    }
}

/// All 13 ways in which the betting can go, with one deal.
#[test]
fn three_players_are_paid_by_the_rules_of_szafron() {
    let game = three();
    for (moves, expected) in [
        // Nobody bets: the ace of seat 1 wins the antes.
        ("check check check", [-1, 2, -1]),
        // Seat 0 bets with the king.
        ("bet fold fold", [2, -1, -1]),
        ("bet fold call", [3, -1, -2]),
        ("bet call fold", [-2, 3, -1]),
        ("bet call call", [-2, 4, -2]),
        // Seat 1 bets with the ace. Seat 2 answers before seat 0.
        ("check bet fold fold", [-1, 2, -1]),
        ("check bet fold call", [-2, 3, -1]),
        ("check bet call fold", [-1, 3, -2]),
        ("check bet call call", [-2, 4, -2]),
        // Seat 2 bets with the queen.
        ("check check bet fold fold", [-1, -1, 2]),
        ("check check bet fold call", [-1, 3, -2]),
        ("check check bet call fold", [3, -1, -2]),
        ("check check bet call call", [-2, 4, -2]),
    ] {
        let state = play(&game, &format!("K A Q {moves}"));
        assert_eq!(game.node(&state), Node::Terminal, "{moves}");
        let mut returns = [99; 3];
        game.returns(&state, &mut returns);
        assert_eq!(returns, expected, "{moves}");
    }
}

#[test]
fn what_is_legal_and_who_acts() {
    let expected = [
        (game(kuhn()), "Q J", 0, "check bet"),
        (game(kuhn()), "Q J check", 1, "check bet"),
        (game(kuhn()), "Q J check bet", 0, "fold call"),
        (game(leduc()), "Qh Js", 0, "check bet"),
        (game(leduc()), "Qh Js bet", 1, "fold call raise"),
        // The bet was the first of the two raises.
        (game(leduc()), "Qh Js bet raise", 0, "fold call"),
        (game(leduc()), "Qh Js check bet raise", 1, "fold call"),
        // The first player begins the second round, whoever ended the first.
        (game(leduc()), "Qh Js check check Kh", 0, "check bet"),
        (game(leduc()), "Qh Js bet call Kh", 0, "check bet"),
        (
            game(leduc()),
            "Qh Js bet raise call Kh bet",
            1,
            "fold call raise",
        ),
        // Three players: after a bet, the next seat answers first.
        (three(), "Q K J", 0, "check bet"),
        (three(), "Q K J check", 1, "check bet"),
        (three(), "Q K J check check", 2, "check bet"),
        (three(), "Q K J bet", 1, "fold call"),
        (three(), "Q K J bet fold", 2, "fold call"),
        (three(), "Q K J check bet", 2, "fold call"),
        (three(), "Q K J check bet call", 0, "fold call"),
        (three(), "Q K J check check bet fold", 1, "fold call"),
    ];
    for (game, deal, seat, moves) in expected {
        let state = play(&game, deal);
        let by = Seat::new(seat);
        assert_eq!(game.node(&state), Node::Decision(by.into()), "{deal}");
        let mut names = Vec::new();
        for action in legal(&game, &state, by).iter() {
            let mut name = String::new();
            game.action_name(Actor::Seat(by), action, &mut name);
            names.push(name);
        }
        assert_eq!(names.join(" "), moves, "{deal}");
    }
}
