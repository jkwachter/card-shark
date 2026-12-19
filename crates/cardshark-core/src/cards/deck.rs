use super::{DeckBuilder, Label, ParseCardError};

/// One kind of card in a [`Deck`], as a small number.
///
/// Only the deck it came from can say what it stands for. The order of card
/// types is the order in which the deck lists them, not their strength.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CardType(pub(super) u16);

impl CardType {
    /// The number of this type, from 0 to [`Deck::type_count`] - 1.
    pub fn index(self) -> usize {
        usize::from(self.0)
    }
}

/// A property that cards of a [`Deck`] can have.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Attribute(pub(super) u16);

impl Attribute {
    /// The position of this attribute in the deck's list.
    pub fn index(self) -> usize {
        usize::from(self.0)
    }
}

/// One value of an [`Attribute`].
///
/// Values of different attributes are never equal, even if both attributes list
/// the same values, as the two ends of a domino do. Compare those by
/// [`index`](Value::index). Within an attribute, the order is the one in which
/// the deck lists the values. Whether that order means anything is for the game
/// to say.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Value {
    pub(super) attribute: Attribute,
    pub(super) index: u16,
}

impl Value {
    /// The attribute that this is a value of.
    pub fn attribute(self) -> Attribute {
        self.attribute
    }

    /// The number of this value, from 0 to [`Deck::value_count`] - 1.
    pub fn index(self) -> usize {
        usize::from(self.index)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct AttributeData {
    pub(super) name: String,
    pub(super) values: Vec<Label>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct CardData {
    pub(super) label: Label,
    pub(super) copies: usize,
}

/// The definition of a deck. It never changes after it is built.
///
/// Card types, attributes and values are only meaningful for the deck they
/// came from. A method that is given one with a number this deck does not have
/// panics, as an index outside a slice does; a number that exists here too
/// cannot be recognised as foreign. No method that takes or returns only
/// these small numbers allocates memory.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Deck {
    pub(super) id: String,
    pub(super) version: u32,
    pub(super) attributes: Vec<AttributeData>,
    pub(super) cards: Vec<CardData>,
    /// For each card type in turn, its value of each attribute.
    pub(super) values: Vec<Option<Value>>,
    pub(super) card_count: usize,
}

impl Deck {
    /// Starts the definition of a deck. `id` consists of lower-case ASCII
    /// letters, digits and hyphens; `version` starts at 1. The
    /// [module description](super) says when it has to rise.
    pub fn builder(id: impl Into<String>, version: u32) -> DeckBuilder {
        DeckBuilder::new(id.into(), version)
    }

    /// The name of this deck in stored data.
    pub fn id(&self) -> &str {
        &self.id
    }

    /// The version of this definition.
    pub fn version(&self) -> u32 {
        self.version
    }

    /// The number of card types.
    pub fn type_count(&self) -> usize {
        self.cards.len()
    }

    /// The number of cards, all copies counted.
    pub fn card_count(&self) -> usize {
        self.card_count
    }

    /// The card type with this number, or `None` if there is none.
    pub fn card_type(&self, index: usize) -> Option<CardType> {
        if index < self.cards.len() {
            u16::try_from(index).ok().map(CardType)
        } else {
            None
        }
    }

    /// All card types, in canonical order.
    pub fn card_types(&self) -> impl DoubleEndedIterator<Item = CardType> + '_ {
        (0..self.cards.len()).map(|i| CardType(number(i)))
    }

    /// Every single card, in canonical order. A type with three copies appears
    /// three times in a row.
    pub fn cards(&self) -> impl DoubleEndedIterator<Item = CardType> + '_ {
        self.card_types()
            .flat_map(|card| (0..self.copies(card)).map(move |_| card))
    }

    /// How many copies of this card type the deck holds. At least 1.
    pub fn copies(&self, card: CardType) -> usize {
        self.cards[card.index()].copies
    }

    /// How this card type is written.
    pub fn label(&self, card: CardType) -> &Label {
        &self.cards[card.index()].label
    }

    /// Finds a card type by its name, symbol or code, in exact spelling,
    /// capital letters included. A name or a code always leads to one card
    /// type. A symbol that several card types share is refused, not guessed.
    pub fn parse(&self, text: &str) -> Result<CardType, ParseCardError> {
        let mut matching = self
            .card_types()
            .filter(|&card| self.label(card).matches(text));
        let error = |ambiguous, codes| ParseCardError {
            text: text.to_owned(),
            deck: self.id.clone(),
            ambiguous,
            codes,
        };
        match (matching.next(), matching.next()) {
            (Some(card), None) => Ok(card),
            (None, _) => Err(error(false, self.some_codes(|_| true))),
            (Some(_), Some(_)) => Err(error(true, self.some_codes(|label| label.matches(text)))),
        }
    }

    /// The codes of the chosen card types, or of the first ones if there are
    /// very many.
    fn some_codes(&self, chosen: impl Fn(&Label) -> bool) -> String {
        const SHOWN: usize = 100;
        let labels = self.cards.iter().map(|card| &card.label);
        let codes: Vec<_> = labels.filter(|l| chosen(l)).map(Label::code).collect();
        let mut text = codes[..codes.len().min(SHOWN)].join(" ");
        if codes.len() > SHOWN {
            text.push_str(&format!(" and {} more", codes.len() - SHOWN));
        }
        text
    }

    /// All attributes. A deck may have none.
    pub fn attributes(&self) -> impl DoubleEndedIterator<Item = Attribute> + '_ {
        (0..self.attributes.len()).map(|i| Attribute(number(i)))
    }

    /// The attribute with this name, or `None` if the deck does not have it.
    pub fn attribute_named(&self, name: &str) -> Option<Attribute> {
        self.attributes()
            .find(|&attribute| self.attribute_name(attribute) == name)
    }

    /// The name of an attribute.
    pub fn attribute_name(&self, attribute: Attribute) -> &str {
        &self.attributes[attribute.index()].name
    }

    /// The number of values an attribute can take. "None" is not one of them.
    pub fn value_count(&self, attribute: Attribute) -> usize {
        self.attributes[attribute.index()].values.len()
    }

    /// All values of an attribute, in the order of the deck definition.
    pub fn values(&self, attribute: Attribute) -> impl DoubleEndedIterator<Item = Value> + '_ {
        (0..self.value_count(attribute)).map(move |i| Value {
            attribute,
            index: number(i),
        })
    }

    /// Finds a value of an attribute by its name, symbol or code, in exact
    /// spelling.
    pub fn value_named(&self, attribute: Attribute, text: &str) -> Option<Value> {
        self.values(attribute)
            .find(|&value| self.value_label(value).matches(text))
    }

    /// How a value is written.
    pub fn value_label(&self, value: Value) -> &Label {
        &self.attributes[value.attribute.index()].values[value.index()]
    }

    /// The value of `attribute` on this card type, or `None` if the card does
    /// not have that attribute.
    pub fn value(&self, card: CardType, attribute: Attribute) -> Option<Value> {
        let width = self.attributes.len();
        assert!(
            attribute.index() < width,
            "deck {:?} has no attribute {}",
            self.id,
            attribute.index()
        );
        self.values[card.index() * width + attribute.index()]
    }
}

/// The number for a position in one of the deck's lists.
fn number(position: usize) -> u16 {
    u16::try_from(position).expect("`DeckBuilder::build` refuses lists this long")
}
