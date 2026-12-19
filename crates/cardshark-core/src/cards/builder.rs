use std::collections::HashSet;

use super::deck::{AttributeData, CardData};
use super::label::check_labels;
use super::{Attribute, Deck, DeckError, Label, Value};

/// Collects the definition of a [`Deck`]. Nothing is checked before
/// [`build`](DeckBuilder::build), which then reports all problems at once.
#[derive(Clone, Debug)]
pub struct DeckBuilder {
    id: String,
    version: u32,
    attributes: Vec<AttributeData>,
    cards: Vec<CardEntry>,
}

#[derive(Clone, Debug)]
struct CardEntry {
    data: CardData,
    /// Pairs of attribute name and value, as given.
    values: Vec<(String, String)>,
}

impl DeckBuilder {
    pub(super) fn new(id: String, version: u32) -> Self {
        Self {
            id,
            version,
            attributes: Vec::new(),
            cards: Vec::new(),
        }
    }

    /// Adds an attribute with all the values it can take. The order of the
    /// values becomes their numbering.
    pub fn attribute(
        &mut self,
        name: impl Into<String>,
        values: impl IntoIterator<Item = Label>,
    ) -> &mut Self {
        self.attributes.push(AttributeData {
            name: name.into(),
            values: values.into_iter().collect(),
        });
        self
    }

    /// Adds a card type. The order of these calls becomes the numbering.
    ///
    /// The name and the code of `label` must belong to this card type alone;
    /// its symbol may be shared. See [`Label`].
    ///
    /// `values` holds pairs of an attribute and the name, symbol or code of
    /// its value. Attributes that the card does not have are left out.
    pub fn card(&mut self, label: Label, copies: usize, values: &[(&str, &str)]) -> &mut Self {
        self.cards.push(CardEntry {
            data: CardData { label, copies },
            values: values
                .iter()
                .map(|&(attribute, value)| (attribute.to_owned(), value.to_owned()))
                .collect(),
        });
        self
    }

    /// Checks the definition and builds the deck.
    pub fn build(&self) -> Result<Deck, DeckError> {
        let mut problems = Vec::new();
        self.check_identity(&mut problems);
        self.check_attributes(&mut problems);
        self.check_cards(&mut problems);
        let values = self.resolve_values(&mut problems);
        if !problems.is_empty() {
            return Err(DeckError {
                deck: self.id.clone(),
                problems,
            });
        }
        Ok(Deck {
            id: self.id.clone(),
            version: self.version,
            attributes: self.attributes.clone(),
            cards: self.cards.iter().map(|card| card.data.clone()).collect(),
            values,
            card_count: self.cards.iter().map(|card| card.data.copies).sum(),
        })
    }

    fn check_identity(&self, problems: &mut Vec<String>) {
        let allowed = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-';
        if self.id.is_empty() || !self.id.chars().all(allowed) {
            problems.push("the id must consist of a-z, 0-9 and hyphens".to_owned());
        }
        if self.version == 0 {
            problems.push("versions start at 1, not at 0".to_owned());
        }
    }

    fn check_attributes(&self, problems: &mut Vec<String>) {
        check_count("attributes", self.attributes.len(), problems);
        let mut names = HashSet::new();
        for attribute in &self.attributes {
            let name = &attribute.name;
            if name.is_empty() || name.trim() != name || name.contains(char::is_control) {
                problems.push(format!(
                    "the attribute name {name:?} must be text without control characters \
                     and without white space at either end"
                ));
            }
            if !names.insert(name) {
                problems.push(format!("the attribute {name:?} is defined twice"));
            }
            if attribute.values.is_empty() {
                problems.push(format!("the attribute {name:?} has no values"));
            }
            check_count(
                &format!("values of {name:?}"),
                attribute.values.len(),
                problems,
            );
            check_labels(
                &format!("{name:?} value"),
                attribute.values.iter(),
                false,
                problems,
            );
        }
    }

    fn check_cards(&self, problems: &mut Vec<String>) {
        if self.cards.is_empty() {
            problems.push("the deck has no cards".to_owned());
        }
        check_count("card types", self.cards.len(), problems);
        let labels = self.cards.iter().map(|card| &card.data.label);
        check_labels("card", labels, true, problems);
        // Keeps the number of all cards below 2^32.
        let limit = usize::from(u16::MAX);
        for (i, card) in self.cards.iter().enumerate() {
            let (name, copies) = (card.data.label.name(), card.data.copies);
            if copies == 0 {
                problems.push(format!(
                    "card {i} ({name:?}) has 0 copies; leave it out instead"
                ));
            }
            if copies > limit {
                problems.push(format!(
                    "card {i} ({name:?}) has {copies} copies; the limit is {limit}"
                ));
            }
        }
    }

    /// Looks up the values named for each card, in the layout of [`Deck`].
    fn resolve_values(&self, problems: &mut Vec<String>) -> Vec<Option<Value>> {
        let width = self.attributes.len();
        let mut table = vec![None; self.cards.len() * width];
        for (i, card) in self.cards.iter().enumerate() {
            for (attribute_name, text) in &card.values {
                let mut complain = |problem: String| {
                    let name = card.data.label.name();
                    problems.push(format!("card {i} ({name:?}): {problem}"));
                };
                let Some(a) = self
                    .attributes
                    .iter()
                    .position(|attribute| attribute.name == *attribute_name)
                else {
                    complain(format!("the deck defines no attribute {attribute_name:?}"));
                    continue;
                };
                let values = &self.attributes[a].values;
                let Some(v) = values.iter().position(|label| label.matches(text)) else {
                    complain(format!("{attribute_name:?} has no value {text:?}"));
                    continue;
                };
                // Numbers that do not fit are already reported by `check_count`.
                let (Ok(attribute), Ok(index)) = (u16::try_from(a), u16::try_from(v)) else {
                    continue;
                };
                let slot = &mut table[i * width + a];
                if slot.is_some() {
                    complain(format!("{attribute_name:?} is given twice"));
                    continue;
                }
                *slot = Some(Value {
                    attribute: Attribute(attribute),
                    index,
                });
            }
        }
        table
    }
}

fn check_count(what: &str, count: usize, problems: &mut Vec<String>) {
    let limit = usize::from(u16::MAX) + 1;
    if count > limit {
        problems.push(format!("{count} {what} are too many; the limit is {limit}"));
    }
}
