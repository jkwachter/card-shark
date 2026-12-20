use super::Knowledge;
use crate::game::Game;

/// A part of an observation that has a name, such as "open card".
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Field {
    pub name: String,
    /// What its numbers mean, in words for somebody who trains a model.
    pub about: String,
    /// Its numbers form an array of this shape. The last index counts fastest.
    pub shape: Vec<usize>,
}

impl Field {
    pub fn new(name: &str, about: &str, shape: &[usize]) -> Field {
        Field {
            name: name.to_owned(),
            about: about.to_owned(),
            shape: shape.to_vec(),
        }
    }

    /// How many numbers it has.
    pub fn size(&self) -> usize {
        self.shape.iter().product()
    }

    /// Cuts an observation into the parts that belong to these fields.
    ///
    /// # Panics
    /// If it is shorter than all fields together.
    pub fn split<'a>(
        fields: &'a [Field],
        mut observation: &'a mut [f32],
    ) -> impl Iterator<Item = &'a mut [f32]> {
        fields.iter().map(move |field| {
            let part = observation.split_off_mut(..field.size());
            part.expect("the observation is too short")
        })
    }
}

/// Turns what a seat knows into numbers for a model.
///
/// The public state of a game is the encoding of the view of
/// [`Viewer::Public`](super::Viewer::Public).
///
/// A layout that has been published never changes. A better one is another
/// encoder beside it with the next version, so models keep the one they know.
pub trait Encoder<G: Game>: Send + Sync {
    /// Rises with every change to the meaning of a number.
    fn version(&self) -> u32;
    fn shape(&self) -> &[usize];
    /// The parts of the observation, in the order in which they stand. Together
    /// they are the whole observation. Only an encoder for a test may leave them
    /// out; [`check::encoder_is_sound`](crate::game::check::encoder_is_sound)
    /// asks for them.
    fn fields(&self) -> &[Field] {
        &[]
    }
    /// Fills `out`, which has as many numbers as the shape says. It may still
    /// hold the observation of another seat, so every number is overwritten.
    fn encode(&self, game: &G, knowledge: &Knowledge, out: &mut [f32]);
}
