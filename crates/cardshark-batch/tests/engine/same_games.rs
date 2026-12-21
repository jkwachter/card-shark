//! Every row of the batch, compared with the same games played by `play` and
//! with the random-number contract applied by hand.

use std::ops::Range;

use cardshark_batch::{one_seed, Batch, LegalAction};
use cardshark_core::game::{play, Action, Actor, Game, GameNumber, Mask, Seat};
use cardshark_core::rng::{GameAddress, Origin, RootKey};
use cardshark_core::view::{Encoder, SeatView, Viewer};
use cardshark_games::small_poker::{kuhn, SmallPoker};

use crate::hearts::Hearts;
use crate::{leduc_batch, leduc_game, random_step, KeyBytes, SEED, SIZE};

/// What a table shows while one seat decides, and what it does.
struct Turn {
    seat: usize,
    key: Vec<u8>,
    legal: Vec<LegalAction>,
    observation: Vec<f32>,
    mask: Vec<bool>,
    action: usize,
}

struct Played {
    turns: Vec<Turn>,
    returns: Vec<i64>,
    /// What each seat sees at the end, one after the other.
    finals: Vec<f32>,
}

fn observation<G: Game>(game: &G, view: &SeatView, size: usize) -> Vec<f32> {
    let mut out = vec![0.0; size];
    KeyBytes([size]).encode(game, view.knowledge(), &mut out);
    out
}

fn in_words<G: Game>(game: &G, seat: usize, action: Action) -> LegalAction {
    let mut name = String::new();
    game.action_name(Actor::Seat(Seat::new(seat)), action, &mut name);
    let number = i64::try_from(action.index()).unwrap();
    LegalAction { number, name }
}

/// One whole game with random actions, without the batch.
fn by_play<G: Game>(game: &G, carried: &[i64], size: usize, env: u32, number: u64) -> Played {
    let address = GameAddress::new(RootKey::from_seed(SEED), Origin::Test, env, number).unwrap();
    let key = address.shuffle(0);
    let mut dealer = key.draws();
    let mut decided = vec![0; game.seats()];
    let mut turns = Vec::new();
    let choose = |view: &SeatView, mask: &Mask| {
        let Viewer::Seat(seat) = view.knowledge().viewer() else {
            panic!("a spectator decides");
        };
        let seat = seat.index();
        let legal: Vec<Action> = mask.iter().collect();
        let mut draws = key.agent(u32::try_from(seat).unwrap(), decided[seat]);
        decided[seat] += 1;
        let r = draws.below(u64::try_from(legal.len()).unwrap());
        let action = legal[usize::try_from(r).unwrap()];
        turns.push(Turn {
            seat,
            key: view.knowledge().key(),
            legal: legal
                .iter()
                .map(|&action| in_words(game, seat, action))
                .collect(),
            observation: observation(game, view, size),
            mask: (0..game.action_count())
                .map(|i| mask.contains(Action::new(i)))
                .collect(),
            action: action.index(),
        });
        action
    };
    let place = GameNumber {
        env,
        game: number,
        shuffle: 0,
    };
    let finished = play(game, carried, place, |n| dealer.below(n), choose).unwrap();
    let mut state = game.start(carried).unwrap();
    for made in &finished.moves {
        assert!(game.apply(&mut state, made.by, made.action).is_ok());
    }
    let mut view = SeatView::new();
    let finals = (0..game.seats()).flat_map(|seat| {
        view.fill(game, &state, Viewer::Seat(Seat::new(seat)));
        observation(game, &view, size)
    });
    Played {
        turns,
        finals: finals.collect(),
        returns: finished.returns,
    }
}

/// Plays random steps at one table for each of these environment numbers, and
/// compares every row. Returns the number of games that ended.
fn compare<G: Game>(
    game: impl Fn() -> G,
    carried: &[i64],
    size: usize,
    envs: Range<u32>,
    steps: usize,
) -> usize {
    let plain = game();
    let (seats, count) = (plain.seats(), plain.action_count());
    let counters = one_seed(SEED, Origin::Test, envs.clone());
    let mut batch = Batch::new(game(), KeyBytes([size]), counters, carried).unwrap();
    let mut rows = batch.rows();
    batch.observe(&mut rows.out()).unwrap();
    // For each table the number of its game, the turn in it, and the game.
    let first = |env| (0, 0, by_play(&plain, carried, size, env, 0));
    let mut at: Vec<(u64, usize, Played)> = envs.clone().map(first).collect();
    let (mut actions, mut ended) = (vec![0; at.len()], 0);
    for _ in 0..steps {
        batch.random_actions(&mut actions).unwrap();
        for (table, (number, turn, played)) in at.iter().enumerate() {
            let turn = &played.turns[*turn];
            assert_eq!(batch.number(table).game, *number);
            assert_eq!(usize::try_from(rows.seats[table]).unwrap(), turn.seat);
            assert_eq!(batch.info_state_key(table).unwrap(), turn.key);
            assert_eq!(batch.legal_actions(table).unwrap(), turn.legal);
            assert_eq!(rows.masks[table * count..][..count], turn.mask);
            assert_eq!(rows.observations[table * size..][..size], turn.observation);
            assert_eq!(usize::try_from(actions[table]).unwrap(), turn.action);
        }
        let before = rows.finals.clone().unwrap();
        batch.step(&actions, &mut rows.out()).unwrap();
        for (table, env) in envs.clone().enumerate() {
            let (number, turn, played) = &mut at[table];
            *turn += 1;
            let over = *turn == played.turns.len();
            assert_eq!(rows.done[table], over);
            let returns = &rows.returns[table * seats..][..seats];
            let part = table * seats * size..(table + 1) * seats * size;
            let finals = &rows.finals.as_ref().unwrap()[part.clone()];
            if over {
                assert_eq!(returns, played.returns);
                assert_eq!(finals, played.finals);
                ended += 1;
                let next = *number + 1;
                at[table] = (next, 0, by_play(&plain, carried, size, env, next));
            } else {
                assert!(returns.iter().all(|&result| result == 0));
                assert_eq!(finals, &before[part]);
            }
        }
    }
    ended
}

#[test]
fn many_tables_play_the_games_of_the_contract() {
    let ended = compare(leduc_game, &[], SIZE, 0..256, 40);
    assert!(ended > 1_000, "only {ended} games");
    let kuhn_game = || SmallPoker::new(&kuhn().default_variant());
    compare(kuhn_game, &[], SIZE, 0..64, 40);
}

#[test]
fn one_table_alone_plays_the_same_games() {
    let ended = compare(leduc_game, &[], SIZE, 5..6, 400);
    assert!(ended > 40, "only {ended} games");
}

/// In the first hand, all four seats choose three cards at the same time.
#[test]
fn seats_that_decide_at_once_are_asked_one_after_the_other() {
    let (carried, size) = ([1, 0, 0, 0, 0], 1_200);
    let ended = compare(Hearts::new, &carried, size, 0..4, 140);
    assert_eq!(ended, 8);
    let played = by_play(&Hearts::new(), &carried, size, 0, 0);
    let seats: Vec<usize> = played.turns.iter().map(|turn| turn.seat).collect();
    assert_eq!(seats[..12], [0, 0, 0, 1, 1, 1, 2, 2, 2, 3, 3, 3]);
    assert_eq!(seats.len(), 12 + 52);
}

/// A step for the speed targets is one decision of a player. Dealing is not
/// counted, and the batch makes exactly one decision at each table in a step.
/// By the rules, a random game of Leduc has 65/16 decisions on average, so 1,000
/// games have about 4,062, give or take 43.
#[test]
fn a_step_is_one_decision_at_each_table() {
    const GAMES: u64 = 1_000;
    let turns = |number| by_play(&leduc_game(), &[], SIZE, 0, number).turns.len();
    let decisions: usize = (0..GAMES).map(turns).sum();
    let mut batch = leduc_batch(one_seed(SEED, Origin::Test, 0..1));
    let (mut rows, mut steps) = (batch.rows(), 0);
    while batch.number(0).game < GAMES {
        random_step(&mut batch, &mut rows);
        steps += 1;
    }
    assert_eq!((steps, decisions), (4_057, 4_057));
}
