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

/// A text that does not stand for exactly one card type of the deck.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParseCardError {
    pub(super) text: String,
    pub(super) deck: String,
    /// Whether the text is the symbol of several card types.
    pub(super) ambiguous: bool,
    /// The codes to choose from.
    pub(super) codes: String,
}

impl fmt::Display for ParseCardError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (text, deck, codes) = (&self.text, &self.deck, &self.codes);
        if self.ambiguous {
            write!(
                f,
                "several cards of deck {deck:?} have the symbol {text:?}; \
                 expected one of their codes: {codes}"
            )
        } else {
            write!(
                f,
                "{text:?} is no card of deck {deck:?}; expected the name, symbol or \
                 code of one, in exact spelling. Codes: {codes}"
            )
        }
    }
}

impl Error for ParseCardError {}
