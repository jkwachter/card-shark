use std::error::Error;
use std::fmt;

/// A deck definition that cannot be used, with every reason found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeckError {
    pub(super) deck: String,
    pub(super) problems: Vec<String>,
}

impl DeckError {
    /// All problems, one sentence each. There is at least one.
    pub fn problems(&self) -> &[String] {
        &self.problems
    }
}

impl fmt::Display for DeckError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "the definition of deck {:?} is not valid:", self.deck)?;
        for problem in &self.problems {
            write!(f, "\n- {problem}")?;
        }
        Ok(())
    }
}

impl Error for DeckError {}

/// A text that names no card of the deck.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnknownCard {
    pub(super) text: String,
    pub(super) deck: String,
    pub(super) codes: String,
}

impl fmt::Display for UnknownCard {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{:?} is no card of deck {:?}; expected the name, symbol or code of one, \
             in exact spelling. Codes: {}",
            self.text, self.deck, self.codes
        )
    }
}

impl Error for UnknownCard {}
