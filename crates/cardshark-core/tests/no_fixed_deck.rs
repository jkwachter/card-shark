//! This crate must work with decks nobody has thought of yet, so its code may
//! not speak of one particular deck. The search finds words, not assumptions:
//! it is a reminder, and the tests with foreign decks are the proof.

use std::fs;
use std::path::{Path, PathBuf};

const WORDS: [&str; 18] = [
    "suit", "suits", "rank", "ranks", "club", "clubs", "diamond", "diamonds", "heart", "hearts",
    "spade", "spades", "joker", "jokers", "trump", "trumps", "french", "52",
];

/// Splits code into lower-case words, also at `_`. With `at_capitals` it finds
/// the words of `FrenchDeck`, without it those of `RANKS_PER_SUIT`.
fn words(line: &str, at_capitals: bool) -> Vec<String> {
    let mut words = vec![String::new()];
    for c in line.chars() {
        if !c.is_alphanumeric() || (at_capitals && c.is_uppercase()) {
            words.push(String::new());
        }
        if c.is_alphanumeric() {
            words.last_mut().unwrap().extend(c.to_lowercase());
        }
    }
    words.retain(|word| !word.is_empty());
    words
}

fn findings(code: &str) -> Vec<(usize, String)> {
    let mut found = Vec::new();
    for (i, line) in code.lines().enumerate() {
        let line = line.trim_start();
        if line.starts_with("#[cfg(test)]") {
            break;
        }
        if line.starts_with("//") {
            continue;
        }
        let mut all = words(line, true);
        all.extend(words(line, false));
        if all.iter().any(|word| WORDS.contains(&word.as_str())) {
            found.push((i + 1, line.to_owned()));
        }
    }
    found
}

fn source_files(folder: &Path, files: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            source_files(&path, files);
        } else if path.extension().is_some_and(|e| e == "rs") {
            files.push(path);
        }
    }
}

#[test]
fn the_search_finds_what_it_should() {
    for line in [
        "pub fn suit(card: u8) -> u8 {",
        "pub const RANKS_PER_SUIT: usize = 13;",
        "let deck = FrenchDeck::new();",
        "[0; 52]",
    ] {
        assert_eq!(findings(line).len(), 1, "{line}");
    }
    assert!(findings("// the suit\nlet pursuit = 520;").is_empty());
}

#[test]
fn the_code_names_no_particular_deck() {
    let mut files = Vec::new();
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    source_files(&source, &mut files);
    assert!(files.len() > 1);
    for file in files {
        let found = findings(&fs::read_to_string(&file).unwrap());
        assert!(
            found.is_empty(),
            "{} speaks of a particular deck; take it from the deck definition instead: {found:?}",
            file.display()
        );
    }
}
