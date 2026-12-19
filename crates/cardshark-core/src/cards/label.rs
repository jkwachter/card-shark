use std::collections::HashMap;

/// How a card or an attribute value is written.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Label {
    name: String,
    symbol: String,
    code: String,
}

impl Label {
    /// Creates a label. [`DeckBuilder::build`](super::DeckBuilder::build)
    /// checks it.
    ///
    /// - `name` is the full name, to be read aloud.
    /// - `symbol` is what stands on the card. It has no white space.
    /// - `code` is for typing and for files: printable ASCII without spaces,
    ///   so that a list of codes can be separated by spaces. One letter is
    ///   usual for a value, but longer codes are allowed.
    pub fn new(
        name: impl Into<String>,
        symbol: impl Into<String>,
        code: impl Into<String>,
    ) -> Self {
        Self {
            name: name.into(),
            symbol: symbol.into(),
            code: code.into(),
        }
    }

    /// The full name, to be read aloud.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// What stands on the card.
    pub fn symbol(&self) -> &str {
        &self.symbol
    }

    /// The short ASCII form, for typing and for files.
    pub fn code(&self) -> &str {
        &self.code
    }

    pub(super) fn matches(&self, text: &str) -> bool {
        self.texts().contains(&text)
    }

    fn texts(&self) -> [&str; 3] {
        [&self.name, &self.symbol, &self.code]
    }
}

/// Reports every label that cannot be written or read back. `what` names the
/// kind of thing that is labelled.
pub(super) fn check_labels<'a>(
    what: &str,
    labels: impl Iterator<Item = &'a Label>,
    problems: &mut Vec<String>,
) {
    let mut seen: HashMap<&str, usize> = HashMap::new();
    for (i, label) in labels.enumerate() {
        if label.name.is_empty()
            || label.name.trim() != label.name
            || label.name.contains(char::is_control)
        {
            problems.push(format!(
                "{what} {i}: the name {:?} must be text without control characters \
                 and without white space at either end",
                label.name
            ));
        }
        if label.symbol.is_empty()
            || label
                .symbol
                .contains(|c: char| c.is_whitespace() || c.is_control())
        {
            problems.push(format!(
                "{what} {i}: the symbol {:?} must be text without white space",
                label.symbol
            ));
        }
        if label.code.is_empty() || !label.code.chars().all(|c| c.is_ascii_graphic()) {
            problems.push(format!(
                "{what} {i}: the code {:?} must be printable ASCII without spaces",
                label.code
            ));
        }
        // One label may use the same text twice, for example as symbol and
        // code. Two labels may not share any, or reading it back would be a guess.
        let mut reported = None;
        for text in label.texts() {
            let first = *seen.entry(text).or_insert(i);
            if first != i && reported != Some(text) {
                problems.push(format!(
                    "{what} {i}: the text {text:?} already belongs to {what} {first}"
                ));
                reported = Some(text);
            }
        }
    }
}
