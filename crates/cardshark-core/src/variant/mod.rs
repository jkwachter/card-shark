//! The options of a game, documented and checked.
//!
//! - A [`Schema`] documents one game: every option with a description, the
//!   allowed values, the default and a citation, and the rules that have no
//!   option. A missing text does not compile, and an empty one is refused.
//! - A [`Variant`] is one choice of values. It holds no text, so a better
//!   description or another citation never turns it into a different variant.
//! - [`Metadata`] is what follows from a variant and is useful without playing.
//!
//! **A default never changes once it is published.** An option that is added
//! later gets the old behaviour as its default. Otherwise an old variant would
//! come to mean other rules.

mod check;

use std::error::Error;
use std::fmt;
use std::ops::RangeInclusive;

/// Everything there is to say about the options and rules of one game. It can
/// be used once [`Schema::new`] has checked it.
#[derive(Clone, Debug)]
pub struct Definition {
    /// Short and fixed: it identifies the game in variants.
    pub id: &'static str,
    /// The name for people.
    pub name: &'static str,
    pub sources: Vec<Source>,
    pub options: Vec<OptionDefinition>,
    /// What is wrong with values that are each allowed but do not fit together,
    /// in one sentence for each problem. It sees every option with its value.
    pub misfits: fn(&Variant) -> Vec<String>,
    /// Rules that cannot be changed.
    pub rules: Vec<Rule>,
}

/// A text that rules are taken from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Source {
    /// How citations refer to it.
    pub key: &'static str,
    pub title: &'static str,
    pub address: Option<&'static str>,
    /// When it was read, as year-month-day.
    pub accessed: &'static str,
}

/// Where a rule or a default comes from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Citation {
    Source {
        key: &'static str,
        /// Page, paragraph or clause.
        place: &'static str,
    },
    /// No source says it, so we decided.
    OurChoice { reason: &'static str },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OptionDefinition {
    pub name: &'static str,
    pub description: &'static str,
    pub allowed: Allowed,
    pub default: Value,
    /// Where the default comes from.
    pub citation: Citation,
    /// True as long as nothing but the default can be played. Other allowed
    /// values are refused with a message that says so.
    pub only_default_yet: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rule {
    pub text: &'static str,
    pub citation: Citation,
}

/// The value of an option.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Value {
    Number(i64),
    Numbers(Vec<i64>),
}

/// The values an option can take.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Allowed {
    Number(RangeInclusive<i64>),
    Numbers {
        each: RangeInclusive<i64>,
        count: RangeInclusive<usize>,
    },
}

impl Allowed {
    fn contains(&self, value: &Value) -> bool {
        match (self, value) {
            (Allowed::Number(range), Value::Number(n)) => range.contains(n),
            (Allowed::Numbers { each, count }, Value::Numbers(list)) => {
                count.contains(&list.len()) && list.iter().all(|n| each.contains(n))
            }
            _ => false,
        }
    }
}

/// A checked [`Definition`].
#[derive(Clone, Debug)]
pub struct Schema(Definition);

impl Schema {
    /// Refuses empty texts, names that occur twice, citations of unknown
    /// sources and defaults that are not allowed or do not fit together. Reports
    /// all of them at once.
    pub fn new(definition: Definition) -> Result<Schema, DefinitionError> {
        let mut problems = check::problems(&definition);
        let schema = Schema(definition);
        if problems.is_empty() {
            problems = (schema.0.misfits)(&schema.default_variant());
        }
        if problems.is_empty() {
            Ok(schema)
        } else {
            let game = schema.0.id;
            Err(DefinitionError { game, problems })
        }
    }

    pub fn definition(&self) -> &Definition {
        &self.0
    }

    pub fn default_variant(&self) -> Variant {
        let options = self.0.options.iter();
        Variant {
            game: self.0.id,
            values: options.map(|o| (o.name, o.default.clone())).collect(),
        }
    }

    /// The defaults with these changes: pairs of option and value. Reports all
    /// problems at once.
    pub fn variant(&self, changes: &[(&str, Value)]) -> Result<Variant, VariantError> {
        let mut variant = self.default_variant();
        let mut problems = Vec::new();
        for (i, (name, value)) in changes.iter().enumerate() {
            let Some(at) = self.0.options.iter().position(|o| o.name == *name) else {
                let names: Vec<_> = self.0.options.iter().map(|o| o.name).collect();
                let names = names.join(", ");
                problems.push(format!("there is no option {name:?}; there are: {names}"));
                continue;
            };
            let OptionDefinition {
                allowed,
                default,
                only_default_yet,
                ..
            } = &self.0.options[at];
            if changes[..i].iter().any(|earlier| earlier.0 == *name) {
                problems.push(format!("option {name:?} is given twice"));
            } else if !allowed.contains(value) {
                let mut problem = format!("option {name:?} is {value}, but must be {allowed}");
                if *only_default_yet {
                    problem += &format!("; for now, only {default} is supported");
                }
                problems.push(problem);
            } else if *only_default_yet && value != default {
                problems.push(format!(
                    "option {name:?} = {value} is not supported yet; leave it at {default}"
                ));
            } else {
                variant.values[at].1 = value.clone();
            }
        }
        if problems.is_empty() {
            problems = (self.0.misfits)(&variant);
        }
        if problems.is_empty() {
            Ok(variant)
        } else {
            let game = self.0.id;
            Err(VariantError { game, problems })
        }
    }
}

/// One choice of values for all options of a game. Only a [`Schema`] makes one,
/// so every value in it is allowed.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Variant {
    game: &'static str,
    values: Vec<(&'static str, Value)>,
}

impl Variant {
    /// The id of the game.
    pub fn game(&self) -> &'static str {
        self.game
    }

    /// The options and their values, in the order of the schema.
    pub fn values(&self) -> impl Iterator<Item = (&'static str, &Value)> {
        self.values.iter().map(|(name, value)| (*name, value))
    }

    pub fn get(&self, option: &str) -> Option<&Value> {
        self.values()
            .find_map(|(name, value)| (name == option).then_some(value))
    }
}

/// What follows from a variant. It holds for every deal.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Metadata {
    /// Id and version of the deck.
    pub deck: (String, u32),
    pub seats: usize,
    /// Rises when the number of an action gets another meaning, or when there
    /// are more or fewer numbers. Whoever stores numbers of actions, as in a
    /// trained policy, stores this beside them. A better word for the same action
    /// changes nothing.
    pub action_version: u32,
    pub payoff: Payoff,
    /// Returns are whole numbers. This many make one chip or point.
    pub return_scale: u32,
    /// The smallest and largest return of each seat, in the same whole numbers.
    pub return_bounds: Vec<RangeInclusive<i64>>,
    /// The most actions a seat can choose from at once.
    pub most_legal_actions: usize,
    /// The most decisions in one deal, of all seats together.
    pub most_decisions: usize,
    /// The most actions of chance in one deal.
    pub most_chance_actions: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Payoff {
    /// The returns of all seats sum to zero in every deal.
    ZeroSum,
}

impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Value::Number(n) => write!(f, "{n}"),
            Value::Numbers(list) => write!(f, "{list:?}"),
        }
    }
}

impl fmt::Display for Allowed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Allowed::Number(range) => {
                write!(
                    f,
                    "a whole number from {} to {}",
                    range.start(),
                    range.end()
                )
            }
            Allowed::Numbers { each, count } => write!(
                f,
                "a list of {} to {} whole numbers, each from {} to {}",
                count.start(),
                count.end(),
                each.start(),
                each.end()
            ),
        }
    }
}

/// A definition that cannot be used, with every reason found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DefinitionError {
    pub game: &'static str,
    pub problems: Vec<String>,
}

/// Values that make no variant, with every reason found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VariantError {
    pub game: &'static str,
    pub problems: Vec<String>,
}

impl fmt::Display for DefinitionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "the definition of {:?} is not valid:", self.game)?;
        list(f, &self.problems)
    }
}

impl fmt::Display for VariantError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?} cannot be played like this:", self.game)?;
        list(f, &self.problems)
    }
}

fn list(f: &mut fmt::Formatter<'_>, problems: &[String]) -> fmt::Result {
    problems.iter().try_for_each(|p| write!(f, "\n- {p}"))
}

impl Error for DefinitionError {}
impl Error for VariantError {}
