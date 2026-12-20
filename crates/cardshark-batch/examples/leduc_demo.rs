//! Plays many random hands of Leduc hold'em and shows that they are right:
//!
//! ```text
//! cargo run --release --example leduc_demo -- --hands 1000000 --seed 7
//! cargo run --release --example leduc_demo -- --illegal
//! ```
//!
//! The first prints three hands in words, the speed, the average result next to
//! the exact one, and a fingerprint of all hands. The second tries a move that
//! the rules forbid.

use std::error::Error;
use std::ops::Range;
use std::process::ExitCode;
use std::time::{Duration, Instant};

use cardshark_batch::{one_seed, Batch, BatchError};
use cardshark_core::game::{Action, Actor, Game, Seat};
use cardshark_core::rng::Origin;
use cardshark_core::view::{Encoder, Field};
use cardshark_games::small_poker::{leduc, SmallPoker, SmallPokerEncoder};

/// So many games are played at a time.
const TABLES: u32 = 256;
/// Decisions per second on one core.
const TARGET: f64 = 600_000.0;
/// What player 1 wins per hand if all moves are random, and how far single hands
/// lie from it (standard deviation), both from all possible hands.
const EXACT: f64 = -5.0 / 64.0;
const SPREAD: f64 = 4.5128;
/// What a bet or raise adds before and after the board card is open.
const BETS: [i64; 2] = [2, 4];

/// The most moves in one round: check, bet, raise, call.
const MOVES: usize = 4;
const FOLD: i64 = 0;

type Tables = Batch<SmallPoker, SmallPokerEncoder>;

fn game() -> SmallPoker {
    SmallPoker::new(&leduc().default_variant())
}

fn tables(seed: u64, numbers: Range<u32>) -> Result<Tables, BatchError> {
    let encoder = SmallPokerEncoder::new(&game());
    let counters = one_seed(seed, Origin::Benchmark, numbers);
    Batch::new(game(), encoder, counters, &[])
}

/// Sixteen characters that stand for a list of numbers. If one number changes,
/// they change. Nobody is kept from making two lists with the same characters.
#[derive(Clone, Copy)]
struct Fingerprint(u64);

impl Fingerprint {
    fn add(&mut self, number: u64) {
        self.0 = (self.0.rotate_left(5) ^ number).wrapping_mul(0x517c_c1b7_2722_0a95);
    }
}

struct Totals {
    hands: u32,
    /// What player 1 won in all hands together.
    won: i64,
    fingerprint: Fingerprint,
    /// Decisions per second.
    speed: f64,
}

/// Plays the first hands of each table, as many at one as at another. A set that
/// ended with the hands that are over first would have too many short ones.
fn play_hands(hands: u32, seed: u64) -> Result<Totals, BatchError> {
    let count = TABLES.min(hands);
    let mut batch = tables(seed, 0..count)?;
    let mut rows = batch.rows();
    let mut actions = vec![0; rows.seats.len()];
    let (seats, size) = (game().seats(), rows.observations.len() / actions.len());
    let mut left: Vec<u32> = (0..count)
        .map(|table| hands / count + u32::from(table < hands % count))
        .collect();
    let mut prints = vec![Fingerprint(0); left.len()];
    let (mut won, mut steps, mut time) = (0, 0_u32, Duration::ZERO);
    while left.iter().any(|&left| left > 0) {
        let start = Instant::now();
        batch.random_actions(&mut actions)?;
        batch.step(&actions, &mut rows.out())?;
        time += start.elapsed();
        steps += 1;
        for (table, left) in left.iter_mut().enumerate().filter(|(_, left)| **left > 0) {
            let print = &mut prints[table];
            print.add(actions[table].cast_unsigned());
            if rows.done[table] {
                *left -= 1;
                let returns = &rows.returns[table * seats..][..seats];
                won += returns[0];
                returns
                    .iter()
                    .for_each(|won| print.add(won.cast_unsigned()));
                let finals = rows.finals.as_ref().expect("wanted");
                let finals = &finals[table * seats * size..][..seats * size];
                let bits = finals.iter().map(|number| u64::from(number.to_bits()));
                bits.for_each(|bits| print.add(bits));
            }
        }
    }
    let mut fingerprint = Fingerprint(0);
    prints.iter().for_each(|print| fingerprint.add(print.0));
    Ok(Totals {
        hands,
        won,
        fingerprint,
        speed: f64::from(steps) * f64::from(count) / time.as_secs_f64(),
    })
}

/// The first hand of a table, in words.
fn first_hand(seed: u64, table: u32) -> Result<String, BatchError> {
    let mut batch = tables(seed, table..table + 1)?;
    let (mut rows, mut action) = (batch.rows(), [0]);
    while !rows.done[0] {
        batch.random_actions(&mut action)?;
        batch.step(&action, &mut rows.out())?;
    }
    Ok(in_words(&rows.finals.expect("wanted"), rows.returns[0]))
}

/// Tells a hand from what both players saw at its end.
fn in_words(finals: &[f32], won: i64) -> String {
    let game = game();
    let encoder = SmallPokerEncoder::new(&game);
    let seen = |player: usize, name: &str| -> Vec<usize> {
        let (fields, start) = (encoder.fields(), player * finals.len() / 2);
        let at = fields.iter().position(|field| field.name == name);
        let (before, field) = fields.split_at(at.expect("a field of Leduc"));
        let start = start + before.iter().map(Field::size).sum::<usize>();
        let numbers = &finals[start..][..field[0].size()];
        (0..numbers.len()).filter(|&i| numbers[i] > 0.0).collect()
    };
    let card = |player, name| {
        let card = game.deck().card_type(*seen(player, name).first()?)?;
        Some(game.deck().label(card).name())
    };
    let cards = [0, 1].map(|player| card(player, "own card").expect("everybody has a card"));
    let board = card(0, "open card");
    let mut lines = vec![
        "Both players pay 1 chip.".to_owned(),
        format!(
            "Player 1 holds the {}, player 2 the {}.",
            cards[0], cards[1]
        ),
    ];
    let (moves, mut folded) = (seen(0, "moves"), false);
    let in_a_round = MOVES * game.action_count();
    for (round, bet) in BETS.into_iter().enumerate() {
        if round == 1 {
            let Some(board) = board else { break };
            lines.push(format!("The board card is the {board}."));
        }
        let moves = moves.iter().filter(|&at| at / in_a_round == round);
        let moves = moves.enumerate().map(|(number, at)| {
            let name = action_name(&game, at % game.action_count());
            let chips = match name.as_str() {
                "bet" => format!(" {bet}"),
                "raise" => format!(" by {bet}"),
                _ => String::new(),
            };
            folded = name == "fold";
            format!("Player {} {name}s{chips}.", number % 2 + 1)
        });
        lines.push(moves.collect::<Vec<_>>().join(" "));
    }
    let (winner, chips) = (usize::from(won < 0), won.abs());
    let rank = |card: &str| card.split(' ').next().map(str::to_owned).expect("a rank");
    let how = if folded {
        String::new()
    } else if board.map(rank) == Some(rank(cards[winner])) {
        format!(" with a pair of {}s", rank(cards[winner]))
    } else {
        " with the higher card".to_owned()
    };
    let unit = if chips == 1 { "chip" } else { "chips" };
    lines.push(match chips {
        0 => "Equal cards. The pot is split, nobody wins chips.".to_owned(),
        _ => format!("Player {} wins {chips} {unit}{how}.", winner + 1),
    });
    lines.iter().map(|line| format!("  {line}\n")).collect()
}

fn action_name(game: &SmallPoker, action: usize) -> String {
    let (mut name, by) = (String::new(), Actor::Seat(Seat::new(0)));
    game.action_name(by, Action::new(action), &mut name);
    name
}

/// With commas, as in 1,000,000.
fn grouped(number: u64) -> String {
    let digits = number.to_string();
    let parts = digits.as_bytes().rchunks(3).rev();
    let parts: Vec<_> = parts.map(String::from_utf8_lossy).collect();
    parts.join(",")
}

/// Everything that stands before the speed.
fn hands_in_words(hands: u32, seed: u64) -> Result<String, BatchError> {
    let mut text = format!(
        "Leduc hold'em, {} hands of random legal moves, seed {seed}\n\
         Jack is lowest, king highest. A card that matches the board card wins; \
         otherwise the higher card.\n\n",
        grouped(hands.into())
    );
    for table in 0..hands.min(3) {
        let hand = first_hand(seed, table)?;
        text += &format!("Hand {}\n{hand}\n", table + 1);
    }
    Ok(text)
}

fn speed_in_words(speed: f64) -> String {
    let verdict = if speed >= TARGET { "met" } else { "missed" };
    let [speed, target] = [speed, TARGET].map(|speed| {
        let rounded = format!("{speed:.0}");
        grouped(rounded.parse().expect("a whole number"))
    });
    format!(
        "Speed:        {speed} decisions per second on one core. Target {target}: {verdict}\n\
         \x20             Only a run on the reference machine counts.\n"
    )
}

/// Everything that stands after the speed, and whether the average is as expected.
fn results_in_words(totals: &Totals) -> (String, bool) {
    let hands = f64::from(totals.hands);
    let average = f64::from(i32::try_from(totals.won).expect("few chips")) / hands;
    let error = 3.0 * SPREAD / hands.sqrt();
    let (low, high) = (EXACT - error, EXACT + error);
    let inside = (low..=high).contains(&average);
    let verdict = match inside {
        true => "inside",
        false => "OUTSIDE. A correct engine does this for about 1 seed in 370.",
    };
    let text = format!(
        "Average:      player 1 wins {average:.3} chips per hand (minus is a loss). \
         Exact {EXACT:.3}, expected between {low:.3} and {high:.3}: {verdict}\n\
         Fingerprint:  {:016x}\n\
         \x20             Same seed, same fingerprint.\n",
        totals.fingerprint.0
    );
    (text, inside)
}

/// Tries to fold when there is nothing to call. Returns what happened, and
/// whether it is what should happen.
fn forbidden_move() -> Result<(String, bool), BatchError> {
    let mut batch = tables(7, 0..1)?;
    let mut rows = batch.rows();
    batch.observe(&mut rows.out())?;
    let before = (batch.number(0), rows.clone());
    let mut text = "Player 1 is first to act. There is nothing to call.\n\
                    Player 1 tries to fold.\n"
        .to_owned();
    let refusal = match batch.step(&[FOLD], &mut rows.out()) {
        Err(BatchError::Refused(refusal)) => refusal,
        Err(error) => return Err(error),
        Ok(()) => return Ok((text + "The engine ACCEPTED it. That is an error.\n", false)),
    };
    let legal: Vec<_> = refusal.legal.iter().map(|l| l.name.as_str()).collect();
    let (name, legal) = (refusal.name.unwrap_or_default(), legal.join(", "));
    text += &format!("Refused: {name} is not allowed now. Legal: {legal}.\n");
    batch.observe(&mut rows.out())?;
    let unchanged = (batch.number(0), rows) == before;
    text += match unchanged {
        true => "The hand is unchanged: player 1 is still to act and has the same legal moves.\n",
        false => "The hand HAS CHANGED. That is an error.\n",
    };
    Ok((text, unchanged))
}

/// The number of hands and the seed, or `None` for the forbidden move.
fn asked(words: &[String]) -> Result<Option<(u32, u64)>, Box<dyn Error>> {
    if words == ["--illegal"] {
        return Ok(None);
    }
    let (mut hands, mut seed) = (1_000_000, 7);
    for pair in words.chunks(2) {
        let wrong = |problem| format!("{}: {problem}", pair.join(" "));
        match pair {
            [name, number] if name == "--hands" => hands = number.parse().map_err(wrong)?,
            [name, number] if name == "--seed" => seed = number.parse().map_err(wrong)?,
            _ => return Err(format!("unknown: {}", pair.join(" ")).into()),
        }
    }
    match hands {
        0 => Err("at least one hand".into()),
        _ => Ok(Some((hands, seed))),
    }
}

fn main() -> Result<ExitCode, Box<dyn Error>> {
    let words: Vec<String> = std::env::args().skip(1).collect();
    let (text, good) = match asked(&words) {
        Err(problem) => {
            eprintln!("{problem}\nUse: [--hands NUMBER] [--seed NUMBER], or --illegal");
            return Ok(ExitCode::from(2));
        }
        Ok(None) => forbidden_move()?,
        Ok(Some((hands, seed))) => {
            print!("{}", hands_in_words(hands, seed)?);
            let totals = play_hands(hands, seed)?;
            print!("{}", speed_in_words(totals.speed));
            results_in_words(&totals)
        }
    };
    print!("{text}");
    Ok(ExitCode::from(u8::from(!good)))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The same on every system, so a difference shows here first.
    #[test]
    fn the_output_is_the_same_everywhere() {
        let (results, inside) = results_in_words(&play_hands(2_000, 7).unwrap());
        let text = hands_in_words(2_000, 7).unwrap() + &results;
        assert_eq!(text, include_str!("leduc_demo.txt"));
        assert!(inside);
        let another = play_hands(2_000, 8).unwrap().fingerprint.0;
        assert_ne!(another, play_hands(2_000, 7).unwrap().fingerprint.0);
    }

    /// Reads hands as a person would, and works out winner and chips from the
    /// words alone.
    #[test]
    fn the_words_tell_a_hand_by_the_rules() {
        let mut endings = [0; 4];
        for table in 0..500 {
            let text = first_hand(7, table).unwrap();
            let words: Vec<&str> = text.split([' ', '\n', '.', ',']).collect();
            let after = |i: usize, n: usize| words[i + n];
            let (mut paid, mut cards, mut folded) = ([1_i64, 1], Vec::new(), None);
            for (i, word) in words.iter().enumerate() {
                let who = || usize::from(after(i - 1, 0) == "2");
                let number = |n: usize| after(i, n).parse::<i64>().unwrap();
                match *word {
                    "the" if after(i, 2) == "of" => cards.push("jqk".find(&after(i, 1)[..1])),
                    "bets" => paid[who()] += number(1),
                    "raises" => paid[who()] = paid[1 - who()] + number(2),
                    "calls" => paid[who()] = paid[1 - who()],
                    "folds" => folded = Some(who()),
                    _ => {}
                }
            }
            let strength = |player: usize| (cards.get(2) == Some(&cards[player]), cards[player]);
            let (ending, winner) = match folded {
                Some(player) => (0, 1 - player),
                None if strength(0) == strength(1) => (1, 2),
                None => (
                    2 + usize::from(strength(0).0 || strength(1).0),
                    usize::from(strength(1) > strength(0)),
                ),
            };
            endings[ending] += 1;
            let last = text.lines().last().unwrap().trim();
            if ending == 1 {
                assert_eq!(
                    last, "Equal cards. The pot is split, nobody wins chips.",
                    "{text}"
                );
                continue;
            }
            let unit = if paid[1 - winner] == 1 {
                "chip"
            } else {
                "chips"
            };
            let start = format!("Player {} wins {} {unit}", winner + 1, paid[1 - winner]);
            let end = [".", "", " with the higher card.", " with a pair of "][ending];
            assert!(last.starts_with(&(start + end)), "{text}");
        }
        assert!(!endings.contains(&0), "{endings:?}");
    }

    #[test]
    fn a_fold_is_refused_when_there_is_nothing_to_call() {
        let expected = "Player 1 is first to act. There is nothing to call.\n\
             Player 1 tries to fold.\n\
             Refused: fold is not allowed now. Legal: check, bet.\n\
             The hand is unchanged: player 1 is still to act and has the same legal moves.\n";
        assert_eq!(forbidden_move().unwrap(), (expected.to_owned(), true));
    }
}
