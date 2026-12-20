//! The exact probability of every play, from the lists that were made from the
//! papers. Their format is in `data/FORMAT.md` beside them.

use std::collections::HashMap;

use serde_json::Value;

/// How many numbers tell what one seat saw of a game: own card, open card, and
/// up to eight moves.
pub const STORY: usize = 2 + 8;
/// Stands where there is no card or move.
pub const NONE: f32 = -1.0;

pub struct Play {
    pub probability: f64,
    pub returns: [i64; 2],
    /// Its place in [`Exact::histories`].
    pub history: usize,
}

pub struct Exact {
    pub plays: Vec<Play>,
    /// The moves in words, without the cards.
    pub histories: Vec<String>,
    by_story: HashMap<Vec<u32>, usize>,
}

pub const KUHN_LIST: &str =
    include_str!("../../crates/cardshark-games/tests/conformance/data/kuhn_histories.jsonl");
pub const LEDUC_LIST: &str =
    include_str!("../../crates/cardshark-games/tests/conformance/data/leduc_histories.jsonl");

pub fn of(list: &str) -> Exact {
    let mut exact = Exact {
        plays: vec![],
        histories: vec![],
        by_story: HashMap::new(),
    };
    for line in list.lines() {
        exact.add(&serde_json::from_str(line).expect("JSON"));
    }
    let all: f64 = exact.plays.iter().map(|play| play.probability).sum();
    assert!(
        (all - 1.0).abs() < 1e-9,
        "the probabilities add up to {all}"
    );
    exact
}

impl Exact {
    fn add(&mut self, line: &Value) {
        let chance = line["chance"].as_str().expect("a fraction");
        let (top, bottom) = chance.split_once('/').expect("a fraction");
        let number = |text: &str| text.parse::<f64>().expect("a number");
        let mut probability = number(top) / number(bottom);

        let rounds = match line["rounds"].as_array() {
            Some(rounds) => rounds.clone(),
            None => vec![line["steps"].clone()],
        };
        let (mut moves, mut words) = (vec![], vec![]);
        for round in &rounds {
            let mut raised = false;
            for step in round.as_array().expect("steps") {
                let word = step[1].as_str().expect("a word");
                let legal = step[2].as_array().expect("words").len();
                probability /= f64::from(u32::try_from(legal).expect("few"));
                let action = engine_number(word, raised);
                raised |= action >= 3.0;
                moves.push(action);
                words.push(word);
            }
            words.push("/");
        }
        words.pop();
        moves.resize(STORY - 2, NONE);

        let board = card(&line["board"]);
        let story: Vec<f32> = [0, 1]
            .into_iter()
            .flat_map(|seat| [vec![card(&line["deal"][seat]), board], moves.clone()].concat())
            .collect();
        let before = self.by_story.insert(bits(&story), self.plays.len());
        assert_eq!(before, None, "twice in the list: {line}");

        let words = words.join(" ");
        let known = self.histories.iter().position(|history| *history == words);
        let history = known.unwrap_or_else(|| {
            self.histories.push(words);
            self.histories.len() - 1
        });
        let returns = [0, 1].map(|seat| line["returns"][seat].as_i64().expect("chips"));
        self.plays.push(Play {
            probability,
            returns,
            history,
        });
    }

    /// The play that both seats saw like this, seat 0 first.
    pub fn find(&self, seen: &[f32]) -> Option<usize> {
        self.by_story.get(&bits(seen)).copied()
    }

    /// Prints exact and observed values side by side.
    pub fn print_beside(&self, counts: &[u32]) {
        let games: f64 = counts.iter().copied().map(f64::from).sum();
        // The observed share of games, times a value for each play, summed up.
        let sum = |value: &dyn Fn(&Play) -> f64| {
            let each = self.plays.iter().zip(counts);
            each.fold((0.0, 0.0), |(exact, seen), (play, &count)| {
                let value = value(play);
                (
                    exact + play.probability * value,
                    seen + f64::from(count) / games * value,
                )
            })
        };
        let won = |play: &Play| f64::from(i32::try_from(play.returns[0]).expect("few chips"));
        let mean = sum(&won);
        let variance = sum(&|play| (won(play) - mean.0).powi(2)).0;
        println!("  {games} games           exact  observed  standard errors apart");
        let line = |name: &str, (exact, seen): (f64, f64), variance: f64| {
            let apart = (seen - exact) / (variance / games).sqrt();
            println!("  {name:42} {exact:9.6} {seen:9.6} {apart:6.2}");
        };
        line("average return of seat 0", mean, variance);
        for (number, words) in self.histories.iter().enumerate() {
            let share = sum(&|play| f64::from(u8::from(play.history == number)));
            line(words, share, share.0 * (1.0 - share.0));
        }
    }
}

/// `f32` has no hash.
fn bits(numbers: &[f32]) -> Vec<u32> {
    numbers.iter().map(|number| number.to_bits()).collect()
}

/// The engine's number of a card, in deck order: J Q K, or Jh Js Qh Qs Kh Ks.
/// The lists name the two suits a and b; which is which does not matter.
fn card(name: &Value) -> f32 {
    let Some(name) = name.as_str() else {
        return NONE;
    };
    let place = |letters: &str, at: usize| {
        let letter = name.chars().nth(at)?;
        letters.find(letter).and_then(|i| u8::try_from(i).ok())
    };
    let rank = place("JQK", 0).expect("a rank");
    f32::from(place("ab", 1).map_or(rank, |suit| 2 * rank + suit))
}

/// The papers have one word where the engine has two actions, by whether
/// somebody has bet in this round: 0 fold, 1 check, 2 call, 3 bet, 4 raise.
fn engine_number(word: &str, raised: bool) -> f32 {
    match (word, raised) {
        ("fold" | "pass", true) => 0.0,
        ("pass" | "call", false) => 1.0,
        ("bet" | "call", true) => 2.0,
        ("bet" | "raise", false) => 3.0,
        ("raise", true) => 4.0,
        _ => panic!("{word:?} is not possible here"),
    }
}
