//! Cards and decks as data.
//!
//! A [`Deck`] lists the kinds of card it contains, how many copies it holds of
//! each, and what is printed on them. This crate knows no particular deck. The
//! same types describe playing cards, tiles, dominoes or cards with nothing on
//! them but a picture.
//!
//! - A [`CardType`] is one kind of card, not one piece of cardboard. Copies of
//!   a card share one type, so nothing can tell them apart by accident. If
//!   players *can* tell them apart, they are different types.
//! - An [`Attribute`] is a property printed on cards, such as a colour or a
//!   number. The deck names its attributes. A card has one [`Value`] of it or
//!   none, and "none" is never a value in disguise. If a card can show two
//!   values of one kind, as a domino does, the deck defines two attributes.
//! - A [`Label`] is how a card or a value is written: a name to read aloud, a
//!   symbol, and a short ASCII code. Cards that look alike may share a symbol,
//!   but never a name or a code.
//!
//! A deck says what is printed on a card, never what the card is worth. That
//! is the game's business.
//!
//! # Numbering
//!
//! Card types are numbered 0, 1, 2 and so on, in the order in which the deck
//! lists them. Values of an attribute are numbered the same way. [`Deck::cards`]
//! lists every single card in this order, with copies side by side. This is
//! the **canonical order**, used wherever an order of cards is needed.
//!
//! # Identity and version
//!
//! The numbers end up in logs and trained models, and mean something only
//! together with [`Deck::id`] and [`Deck::version`]. Whoever stores card
//! numbers stores these two as well. Once a deck is in use:
//!
//! - Its version rises with every change to its card types, their order, copies
//!   or codes, and to its attributes, their values, the order or codes of
//!   those, or which card has which value.
//! - Correcting a name or a symbol leaves the version alone. So store numbers
//!   or codes, never names or symbols.
//! - The definition of the old version stays available. It is what reads the
//!   old data.
//!
//! # Example
//!
//! ```
//! use cardshark_core::cards::{Deck, Label};
//!
//! let deck = Deck::builder("weather", 1)
//!     .attribute("sky", [Label::new("sun", "☀", "S"), Label::new("rain", "☂", "R")])
//!     .card(Label::new("sunny day", "☀1", "S1"), 3, &[("sky", "sun")])
//!     .card(Label::new("rainy day", "☂1", "R1"), 2, &[("sky", "rain")])
//!     .card(Label::new("eclipse", "●", "E"), 1, &[])
//!     .build()?;
//!
//! assert_eq!(deck.card_count(), 6);
//! let sky = deck.attribute_named("sky").unwrap();
//! let rainy = deck.parse("R1").unwrap();
//! let value = deck.value(rainy, sky).unwrap();
//! assert_eq!(deck.value_label(value).name(), "rain");
//! assert_eq!(deck.value(deck.parse("E").unwrap(), sky), None);
//! # Ok::<(), cardshark_core::cards::DeckError>(())
//! ```

mod builder;
mod deck;
mod error;
mod label;

pub use builder::DeckBuilder;
pub use deck::{Attribute, CardType, Deck, Value};
pub use error::{DeckError, ParseCardError};
pub use label::Label;
