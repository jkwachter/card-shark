//! The contract a second time, as plain as the text, to judge the engine by.
//! Everything in `by_the_text` is written from `src/rng/CONTRACT.md` alone and
//! shares no code with the engine, not even the cipher.

use std::collections::HashSet;
use std::panic::catch_unwind;

use cardshark_core::rng::{GameAddress, GameCounter, Origin, RootKey};

mod by_the_text {
    pub type Key = [u32; 8];

    /// RFC 8439, section 2.3.
    pub fn block(key: Key, place_12_to_15: [u32; 4]) -> [u32; 16] {
        let mut start = [0; 16];
        start[..4].copy_from_slice(&[0x6170_7865, 0x3320_646e, 0x7962_2d32, 0x6b20_6574]);
        start[4..12].copy_from_slice(&key);
        start[12..].copy_from_slice(&place_12_to_15);
        let mut s = start;
        let mut quarter = |a: usize, b: usize, c: usize, d: usize| {
            s[a] = s[a].wrapping_add(s[b]);
            s[d] = (s[d] ^ s[a]).rotate_left(16);
            s[c] = s[c].wrapping_add(s[d]);
            s[b] = (s[b] ^ s[c]).rotate_left(12);
            s[a] = s[a].wrapping_add(s[b]);
            s[d] = (s[d] ^ s[a]).rotate_left(8);
            s[c] = s[c].wrapping_add(s[d]);
            s[b] = (s[b] ^ s[c]).rotate_left(7);
        };
        for _ in 0..10 {
            for i in 0..4 {
                quarter(i, 4 + i, 8 + i, 12 + i);
            }
            for i in 0..4 {
                quarter(i, 4 + (i + 1) % 4, 8 + (i + 2) % 4, 12 + (i + 3) % 4);
            }
        }
        std::array::from_fn(|i| s[i].wrapping_add(start[i]))
    }

    fn word(x: u64) -> u32 {
        u32::try_from(x).unwrap()
    }

    fn half(out: [u32; 16]) -> Key {
        out[..8].try_into().unwrap()
    }

    pub fn shuffle_key(seed: u64, origin: u64, env: u32, game: u64, shuffle: u32) -> Key {
        let m = 1 << 32;
        let root = [word(seed % m), word(seed / m), 0, 0, 0, 0, 0, 0];
        let last = word(origin * (1 << 16) + game / m);
        half(block(root, [shuffle, word(game % m), env, last]))
    }

    fn uniform(w: u32, n: u64, x: impl Fn(u32) -> u64) -> u64 {
        let limit = (1u128 << w) / u128::from(n) * u128::from(n);
        let x = (0..).map(x).find(|&x| u128::from(x) < limit).unwrap();
        x % n
    }

    pub fn deal_draw(s: Key, d: u32, n: u32) -> u32 {
        word(uniform(32, n.into(), |a| deal_word(s, d, a).into()))
    }

    pub fn deal_word(s: Key, d: u32, a: u32) -> u32 {
        block(s, [d / 16, a, 0, 0])[(d % 16) as usize]
    }

    pub fn decision_key(s: Key, k: u32, seat: u32, purpose: u32) -> Key {
        half(block(s, [k, seat, 0, purpose]))
    }

    pub fn wide_draw(key: Key, world: u32, d: u32, n: u64) -> u64 {
        uniform(64, n, |a| {
            let o = block(key, [d / 8, a, world, 0]);
            let j = (2 * (d % 8)) as usize;
            u64::from(o[j]) + (1 << 32) * u64::from(o[j + 1])
        })
    }
}

const SEEDS: [u64; 4] = [0, 7, 1 << 32, u64::MAX];
const GAMES: [u64; 5] = [0, 1, (1 << 32) - 1, 1 << 32, (1 << 48) - 1];
const ENVS: [u32; 3] = [0, 1, u32::MAX];
const SHUFFLES: [u32; 3] = [0, 1, u32::MAX];
const ORIGINS: [(Origin, u64); 6] = [
    (Origin::Training, 1),
    (Origin::Evaluation, 2),
    (Origin::Benchmark, 3),
    (Origin::Lobby, 4),
    (Origin::Test, 5),
    (Origin::Solver, 6),
];

fn address(seed: u64, origin: Origin, env: u32, game: u64) -> GameAddress {
    GameAddress::new(RootKey::from_seed(seed), origin, env, game).unwrap()
}

#[test]
fn the_second_version_has_the_right_cipher() {
    // RFC 8439, section 2.3.2.
    let key = std::array::from_fn(|i| 0x0302_0100 + 0x0404_0404 * u32::try_from(i).unwrap());
    let out = by_the_text::block(key, [1, 0x0900_0000, 0x4a00_0000, 0]);
    assert_eq!((out[0], out[15]), (0xe4e7_f110, 0x4e3c_50a2));
}

/// 1,080 addresses. The ranges from 2^31 + 1 refuse about half of all words, so
/// this also covers later attempts, and that they move no other draw.
#[test]
fn deals_follow_the_text() {
    let ranges = [1, 2, 3, 416, 1 << 31, (1 << 31) + 1, u32::MAX];
    for seed in SEEDS {
        for (origin, number) in ORIGINS {
            for (env, (game, shuffle)) in ENVS.into_iter().flat_map(|env| {
                GAMES
                    .into_iter()
                    .flat_map(move |game| SHUFFLES.map(|shuffle| (env, (game, shuffle))))
            }) {
                let key = by_the_text::shuffle_key(seed, number, env, game, shuffle);
                let mut draws = address(seed, origin, env, game).shuffle(shuffle).draws();
                for (d, n) in (0..70).zip(ranges.into_iter().cycle()) {
                    assert_eq!(draws.below(n), by_the_text::deal_draw(key, d, n));
                }
            }
        }
    }
}

#[test]
fn ten_thousand_whole_decks_follow_the_text() {
    for game in 0..10_000 {
        let key = by_the_text::shuffle_key(3, 5, 0, game, 0);
        let mut draws = address(3, Origin::Test, 0, game).shuffle(0).draws();
        // Some types with several copies, 52 cards in all.
        let mut copies = [1; 40];
        copies[..6].fill(3);
        let mut cards: Vec<usize> = (0..40)
            .flat_map(|t| std::iter::repeat_n(t, copies[t] as usize))
            .collect();
        for d in 0..52 {
            let dealt = draws.choose(copies);
            copies[dealt] -= 1;
            let r = by_the_text::deal_draw(key, d, 52 - d);
            assert_eq!(dealt, cards.remove(r as usize));
        }
    }
}

#[test]
fn agents_and_samplers_follow_the_text() {
    let third = u64::MAX / 3 + 2; // refuses a third of all words
    let ranges = [1, 2, 1326, 84_478_098_072_866_400, third, 1 << 63];
    for (seed, seat, k) in [(0, 0, 0), (9, 3, 1), (u64::MAX, 1, u32::MAX)] {
        let key = by_the_text::shuffle_key(seed, 1, 4, 5, 6);
        let shuffle = address(seed, Origin::Training, 4, 5).shuffle(6);
        let agent = by_the_text::decision_key(key, k, seat, 1);
        let sampler = by_the_text::decision_key(key, k, seat, 2);
        let mut all = vec![(shuffle.agent(seat, k), agent, 0)];
        for world in [0, 1, u32::MAX] {
            all.push((shuffle.sampler(seat, k).world(world), sampler, world));
        }
        for (mut draws, key, world) in all {
            for (d, n) in (0..60).zip(ranges.into_iter().cycle()) {
                assert_eq!(draws.below(n), by_the_text::wide_draw(key, world, d, n));
            }
        }
    }
}

/// Far behind the numbers that fit into 16 bits. The range refuses half of all
/// words, so the second attempts have to be at the right place too.
#[test]
fn late_draws_follow_the_text() {
    const HALF: u32 = (1 << 31) + 1;
    let key = by_the_text::shuffle_key(1, 5, 0, 0, 0);
    let shuffle = address(1, Origin::Test, 0, 0).shuffle(0);
    let (mut deal, mut agent) = (shuffle.draws(), shuffle.agent(2, 3));
    let agent_key = by_the_text::decision_key(key, 3, 2, 1);
    for _ in 0..70_000 {
        deal.below(1);
        agent.below(1);
    }
    for d in 70_000..70_040 {
        assert_eq!(deal.below(HALF), by_the_text::deal_draw(key, d, HALF));
        let third = u64::MAX / 3 + 2;
        let expected = by_the_text::wide_draw(agent_key, 0, d, third);
        assert_eq!(agent.below(third), expected);
    }
}

#[test]
fn the_worked_example_in_the_text_is_right() {
    let text = include_str!("../../src/rng/CONTRACT.md");
    let key = by_the_text::shuffle_key((1 << 32) + 7, 1, 3, 21, 1);
    let words = key.map(|word| format!("{word:08x}"));
    let lines = format!(
        "S =  {}\n     {}\n",
        words[..4].join(" "),
        words[4..].join(" ")
    );
    assert!(text.contains(&lines), "{lines}");

    let mut left = vec!["Jh", "Js", "Qh", "Qs", "Kh", "Ks"];
    let mut draws = address((1 << 32) + 7, Origin::Training, 3, 21)
        .shuffle(1)
        .draws();
    for (d, who) in (0..).zip(["seat 0", "seat 1", "board"]) {
        let (x, n) = (by_the_text::deal_word(key, d, 0), 6 - d);
        let r = draws.below(n);
        let card = left.remove(r as usize);
        let line = format!("| {d} | {who} | {x} | {n} | {r} | {card} |\n");
        assert!(text.contains(&line), "{line}");
    }
}

/// One seed, two environments, training, an evaluation that looks twice, and a
/// stop in the middle of both: no game has the address of another.
#[test]
fn no_game_of_a_run_is_dealt_twice() {
    let root = RootKey::from_seed(7);
    let mut keys = HashSet::new();
    let mut games = 0;
    let mut play = |counter: &mut GameCounter, n: usize| {
        for _ in 0..n {
            let game = counter.next_game().unwrap();
            let mut draws = game.shuffle(0).draws();
            let first: Vec<u32> = (0..4).map(|_| draws.below(u32::MAX)).collect();
            assert!(keys.insert(first), "{game:?}");
            games += 1;
        }
    };
    for env in 0..2 {
        let mut training = GameCounter::new(root, Origin::Training, env);
        let mut evaluation = GameCounter::new(root, Origin::Evaluation, env);
        play(&mut training, 300);
        play(&mut evaluation, 100);
        play(&mut training, 50);
        // The checkpoint holds two numbers.
        let (t, e) = (training.next_number(), evaluation.next_number());
        assert_eq!((t, e), (350, 100));
        let mut training = GameCounter::resume(root, Origin::Training, env, t);
        let mut evaluation = GameCounter::resume(root, Origin::Evaluation, env, e);
        play(&mut evaluation, 100);
        play(&mut training, 300);
    }
    assert_eq!(games, 2 * 850);
}

#[test]
fn numbers_out_of_range_are_errors() {
    let root = RootKey::from_seed(1);
    let error = GameAddress::new(root, Origin::Test, 0, 1 << 48).unwrap_err();
    assert_eq!(
        error.to_string(),
        "game number 281474976710656 is too large; the limit is 281474976710655"
    );
    let mut counter = GameCounter::resume(root, Origin::Test, 0, (1 << 48) - 1);
    assert!(counter.next_game().is_ok());
    assert_eq!(counter.next_game(), Err(error));
    assert_eq!(counter.next_game(), Err(error), "it must not start again");

    let shuffle = address(1, Origin::Test, 0, 0).shuffle(0);
    assert!(catch_unwind(|| shuffle.draws().below(0)).is_err());
    assert!(catch_unwind(|| shuffle.draws().choose([0, 0])).is_err());
    assert!(catch_unwind(|| shuffle.draws().choose([u32::MAX, 2])).is_err());
    assert!(catch_unwind(|| shuffle.agent(0, 0).below(0)).is_err());
    assert!(catch_unwind(|| shuffle.agent(0, 0).below((1 << 63) + 1)).is_err());
}

#[test]
fn messages_do_not_show_keys() {
    let game = address(0xdead_beef, Origin::Lobby, 0, 0);
    let shuffle = game.shuffle(0);
    let shown = format!("{game:?} {shuffle:?} {:?}", shuffle.sampler(0, 0));
    assert!(shown.contains("not shown") && !shown.contains("3735928559"));
    let shown = format!("{:?} {:?}", shuffle.draws(), shuffle.agent(0, 0));
    assert!(shown.contains("not shown"), "{shown}");
}
