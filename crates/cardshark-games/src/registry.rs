use std::error::Error;
use std::fmt;

use cardshark_core::game::{Game, GameVisitor};
use cardshark_core::tree::{TreeError, TreeHandle};
use cardshark_core::variant::{Metadata, Schema, Variant};
use cardshark_core::view::Encoder;

use crate::small_poker::{self, SmallPoker, SmallPokerEncoder};

/// A game that can be found by its id, with everything that can be said about
/// it before it is played.
#[derive(Debug)]
pub struct RegisteredGame {
    schema: fn() -> &'static Schema,
    metadata: fn(&Variant) -> Metadata,
}

/// All games. A new one needs a line here and one in [`visit_game`].
static GAMES: [RegisteredGame; 2] = [
    RegisteredGame {
        schema: small_poker::kuhn,
        metadata: small_poker::metadata,
    },
    RegisteredGame {
        schema: small_poker::leduc,
        metadata: small_poker::metadata,
    },
];

impl RegisteredGame {
    pub fn id(&self) -> &'static str {
        self.schema().definition().id
    }

    /// Its options and rules. [`Schema::variant`] turns a choice of options into
    /// a variant or says what is wrong with it.
    pub fn schema(&self) -> &'static Schema {
        (self.schema)()
    }

    /// What follows from a variant of this game.
    ///
    /// # Panics
    /// If the variant belongs to another game.
    pub fn metadata(&self, variant: &Variant) -> Metadata {
        assert_eq!(variant.game(), self.id(), "a variant of another game");
        (self.metadata)(variant)
    }
}

/// Every game that cardshark has, always in the same order.
pub fn registry() -> &'static [RegisteredGame] {
    &GAMES
}

/// The game with exactly this id.
pub fn find(id: &str) -> Result<&'static RegisteredGame, UnknownGame> {
    let found = registry().iter().find(|game| game.id() == id);
    found.ok_or_else(|| UnknownGame(id.to_owned()))
}

/// Sets up the rules and the encoder of a variant and hands them to `visitor`,
/// with their concrete types.
///
/// # Panics
/// If the variant belongs to no game of the [`registry`].
pub fn visit_game<V: GameVisitor>(variant: &Variant, visitor: V) -> V::Out {
    match variant.game() {
        small_poker::KUHN | small_poker::LEDUC => {
            let game = SmallPoker::new(variant);
            let encoder = SmallPokerEncoder::new(&game);
            visitor.visit(game, encoder)
        }
        _ => panic!("{variant:?} belongs to no registered game"),
    }
}

/// The whole tree of a variant, for exact solvers; it starts with no chips
/// carried in. Tables never use it: they play from states.
///
/// # Panics
/// If the variant belongs to no game of the [`registry`].
pub fn tree(variant: &Variant, max_nodes: usize) -> Result<TreeHandle, TreeError> {
    struct Build<'v>(&'v Variant, usize);

    impl GameVisitor for Build<'_> {
        type Out = Result<TreeHandle, TreeError>;

        fn visit<G: Game, E: Encoder<G> + 'static>(self, game: G, _: E) -> Self::Out {
            let Build(variant, max_nodes) = self;
            let registered = find(variant.game()).expect("a registered game");
            let metadata = registered.metadata(variant);
            TreeHandle::build(&game, variant.clone(), metadata, &[], max_nodes)
        }
    }

    visit_game(variant, Build(variant, max_nodes))
}

/// There is no game with this id.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnknownGame(pub String);

impl fmt::Display for UnknownGame {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let known: Vec<_> = registry().iter().map(RegisteredGame::id).collect();
        let known = known.join(", ");
        write!(f, "there is no game {:?}; there are: {known}", self.0)
    }
}

impl Error for UnknownGame {}
