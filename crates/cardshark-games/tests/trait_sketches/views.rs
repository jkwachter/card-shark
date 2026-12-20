//! What the other files do not cover: picks, refusals, whole games, keys and
//! memory.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::collections::{HashMap, HashSet};

use cardshark_core::game::{
    apply_checked, draw_outcome, legal_actions, play, Action, Actor, Game, GameNumber, Mask, Node,
    Seat,
};
use cardshark_core::view::{SeatView, Viewer};

use super::bridge::{Bridge, BID, PASS};
use super::expected::{case, data, hearts, Parts};
use super::fools_tricks::FoolsTricks;
use super::hearts::Hearts;
use super::{act, numbers, view_of};

thread_local!(static ALLOCATIONS: Cell<usize> = const { Cell::new(0) });

struct Counting;

// SAFETY: every call goes to the system allocator unchanged. `realloc` and
// `alloc_zeroed` use the default versions, which call `alloc`.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        ALLOCATIONS.with(|count| count.set(count.get() + 1));
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        unsafe { System.dealloc(pointer, layout) }
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

/// Jack of diamonds, king of diamonds, king of spades: the pass of seat 1.
const PICKS: [usize; 3] = [37, 45, 47];

#[test]
fn picks_are_a_set_and_only_their_owner_sees_them() {
    let data = data();
    let mut situation = case(&data, "H1")["state"].clone();
    situation["actions"] = serde_json::json!([]);
    let (game, start) = hearts(&data, &situation);
    let seen = |state: &_, seat| Parts::of(&game, state, seat);

    let mut one = start;
    let mut two = start;
    act(&game, &mut one, 1, PICKS[0]);
    act(&game, &mut one, 1, PICKS[2]);
    act(&game, &mut two, 1, PICKS[2]);
    act(&game, &mut two, 1, PICKS[0]);
    assert_eq!(one, two, "the order of the picks is not even in the state");

    // Before the next pick, the seat itself knows what it picked.
    let own = seen(&one, 1);
    assert_eq!(own.mask.len(), 11);
    assert_eq!(own.view.status().to_choose(), 1);
    assert_ne!(own.key, seen(&start, 1).key);
    assert_ne!(own.observation, seen(&start, 1).observation);
    for other in [0, 2, 3] {
        assert_eq!(seen(&one, other), seen(&start, other));
    }

    // Once the choice is made, it leaves key and observation.
    act(&game, &mut one, 1, PICKS[1]);
    let done = seen(&one, 1);
    assert_eq!(done.key, seen(&start, 1).key);
    assert_eq!(done.observation, seen(&start, 1).observation);
    assert_eq!(done.view.status().committed().len(), 3);
    assert!(done.mask.is_empty());
}

#[test]
fn a_refusal_names_the_action_and_what_is_legal() {
    let game = Bridge::new();
    let mut choose = numbers(4);
    let mut state = game.start(&[1, 0, 0]).unwrap();
    while game.node(&state) == Node::Chance {
        let draw = |n| u32::try_from(choose(usize::try_from(n).unwrap())).unwrap();
        let card = draw_outcome(&game, &state, draw);
        assert!(game.apply(&mut state, Actor::Chance, card).is_ok());
    }
    act(&game, &mut state, 0, BID + 33);
    let before = state;
    let mut refused = |seat, action| {
        let by = Actor::Seat(Seat::new(seat));
        let error = apply_checked(&game, &mut state, by, Action::new(action))
            .err()
            .unwrap();
        assert_eq!(state, before);
        error.to_string()
    };
    assert_eq!(
        refused(1, BID),
        "seat 1 may not choose \"1C\" now; legal: pass, double, 7NT"
    );
    println!("{}", refused(2, PASS));
    println!("{}", refused(1, 9_999));
    assert!(apply_checked(&game, &mut state, Actor::Chance, Action::new(0)).is_err());
}

#[test]
fn a_finished_game_can_be_played_again_from_its_moves() {
    let game = Hearts::new();
    let number = GameNumber {
        env: 3,
        game: 5,
        shuffle: 1,
    };
    let (mut cards, mut choose) = (numbers(5), numbers(6));
    let draw = |n| u32::try_from(cards(usize::try_from(n).unwrap())).unwrap();
    let pick = |_: &SeatView, mask: &Mask| mask.iter().nth(choose(mask.count())).unwrap();
    let carried = [1, 0, 0, 0, 0];
    let finished = play(&game, &carried, number, draw, pick).unwrap();
    assert_eq!(finished.number, number);
    assert_eq!(finished.moves.len(), 52 + 12 + 52);

    let mut state = game.start(&carried).unwrap();
    let mut left = 52;
    for step in &finished.moves {
        if let Actor::Seat(seat) = step.by {
            let legal = Parts::of(&game, &state, seat.index()).mask.len();
            assert_eq!(step.legal, legal);
        } else {
            assert_eq!(step.legal, left);
            left -= 1;
        }
        assert!(game.apply(&mut state, step.by, step.action).is_ok());
    }
    assert_eq!(game.node(&state), Node::Terminal);
    let mut returns = vec![0; 4];
    game.returns(&state, &mut returns);
    assert_eq!(returns, finished.returns);
}

#[test]
fn each_outcome_is_drawn_as_often_as_its_weight_says() {
    let game = FoolsTricks::new(None);
    let mut state = game.start(&[]).unwrap();
    super::deal(&game, &mut state, [0, 1, 5]);
    let mut weights = Vec::new();
    game.outcomes(&state, |card, weight| weights.push((card, weight)));
    assert!(weights.iter().any(|entry| entry.1 != weights[0].1));
    let sum = weights.iter().map(|entry| entry.1).sum();
    let mut drawn = (0..sum).map(|number| draw_outcome(&game, &state, |_| number));
    for (card, weight) in weights {
        assert!((0..weight).all(|_| drawn.next() == Some(card)));
    }
}

/// Two situations share a key exactly if the viewer knows the same. Only this
/// test finds a place that betrays a card late in a game, because the checks for
/// all games compare neighbouring moments. Chance and the seats choose among two
/// cards only, so that many situations come again; 50 games would be too few.
#[test]
fn equal_keys_mean_equal_knowledge() {
    let game = FoolsTricks::new(None);
    let mut known: HashMap<Vec<u8>, String> = HashMap::new();
    let mut random = numbers(7);
    let mut choose = |n: usize| random(n.min(2));
    let mut again = 0;
    for _ in 0..200 {
        let mut state = game.start(&[]).unwrap();
        while game.node(&state) != Node::Terminal {
            for viewer in [
                Viewer::Seat(Seat::new(0)),
                Viewer::Seat(Seat::new(1)),
                Viewer::Seat(Seat::new(2)),
                Viewer::Public,
            ] {
                let view = view_of(&game, &state, viewer);
                let all = format!("{:?}", view.knowledge());
                let before = known.insert(view.knowledge().key(), all.clone());
                again += usize::from(before.is_some());
                assert!(before.is_none_or(|before| before == all));
            }
            step(&game, &mut state, &mut choose);
        }
    }
    let different: HashSet<&String> = known.values().collect();
    assert_eq!(different.len(), known.len());
    println!("{} different keys, {again} met again", known.len());
}

fn step<G: Game>(game: &G, state: &mut G::State, choose: &mut dyn FnMut(usize) -> usize) {
    let mut actions = Vec::new();
    let by = match game.node(state) {
        Node::Chance => {
            game.outcomes(state, |action, _| actions.push(action));
            Actor::Chance
        }
        Node::Decision(seats) => {
            let seat = seats.iter().next().unwrap();
            let mut mask = Mask::new();
            legal_actions(game, &view_of(game, state, Viewer::Seat(seat)), &mut mask);
            actions.extend(mask.iter());
            Actor::Seat(seat)
        }
        Node::Terminal => panic!("the game is over"),
    };
    assert!(game
        .apply(state, by, actions[choose(actions.len())])
        .is_ok());
}

/// Views are filled for every decision in training, so a view that is used
/// again may not ask for memory.
#[test]
fn filling_a_view_again_allocates_nothing() {
    fn check<G: Game>(game: &G, carried: &[i64]) {
        let mut state = game.start(carried).unwrap();
        let mut states = vec![state];
        let mut choose = numbers(8);
        while game.node(&state) != Node::Terminal {
            step(game, &mut state, &mut choose);
            states.push(state);
        }
        let (mut view, mut key) = (SeatView::new(), Vec::new());
        let mut fill_all = || {
            let before = ALLOCATIONS.get();
            for state in &states {
                for viewer in (0..4)
                    .map(|seat| Viewer::Seat(Seat::new(seat)))
                    .chain([Viewer::Public])
                {
                    view.fill(game, state, viewer);
                    key.clear();
                    view.knowledge().write_key(&mut key);
                }
            }
            ALLOCATIONS.get() - before
        };
        assert!(fill_all() > 0, "the counter does not count");
        assert_eq!(fill_all(), 0);
    }
    check(&Hearts::new(), &[1, 0, 0, 0, 0]);
    check(&Bridge::new(), &[1, 0, 0]);
}
