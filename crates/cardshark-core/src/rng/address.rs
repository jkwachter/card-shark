use std::fmt;

use super::cipher::Key;
use super::draws::ShuffleKey;

/// The start of all random numbers of a run. Section 1 of the
/// [contract](super#1-root-key).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RootKey(Key);

impl RootKey {
    /// The root key of a seed. Every seed is allowed.
    pub fn from_seed(seed: u64) -> Self {
        let [a, b, c, d, e, f, g, h] = seed.to_le_bytes();
        let low = u32::from_le_bytes([a, b, c, d]);
        let high = u32::from_le_bytes([e, f, g, h]);
        Self(Key([low, high, 0, 0, 0, 0, 0, 0]))
    }
}

/// What a game is for. Games of different origins never share their cards, even
/// with one seed.
///
/// Where a game runs is not an origin: another computer gets its own range of
/// environment numbers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Origin {
    Training,
    Evaluation,
    Benchmark,
    Lobby,
    Test,
    /// The chance events and moves that a sampling solver makes up.
    Solver,
}

impl Origin {
    /// The numbers are part of the contract. Never change or reuse one.
    fn number(self) -> u16 {
        match self {
            Self::Training => 1,
            Self::Evaluation => 2,
            Self::Benchmark => 3,
            Self::Lobby => 4,
            Self::Test => 5,
            Self::Solver => 6,
        }
    }
}

/// Where the random numbers of one game are found.
///
/// Games with equal addresses get equal cards. That is how a game is repeated,
/// and how a set of mirrored games is played: take one address from the
/// [`GameCounter`] and use it for every game of the set.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GameAddress {
    root: RootKey,
    origin: Origin,
    env: u32,
    game: u64,
}

impl GameAddress {
    /// The number of games that can be told apart: 2^48.
    const GAMES: u64 = 1 << 48;

    /// The address of a game by its number. To play new games, use a
    /// [`GameCounter`] instead.
    pub fn new(
        root: RootKey,
        origin: Origin,
        env: u32,
        game: u64,
    ) -> Result<Self, GameNumberTooLarge> {
        if game >= Self::GAMES {
            return Err(GameNumberTooLarge { game });
        }
        Ok(Self {
            root,
            origin,
            env,
            game,
        })
    }

    /// What the game is for.
    pub fn origin(self) -> Origin {
        self.origin
    }

    /// The number of the environment.
    pub fn env(self) -> u32 {
        self.env
    }

    /// The number of the game.
    pub fn game(self) -> u64 {
        self.game
    }

    /// The key of a shuffle, counted from 0 within the game.
    pub fn shuffle(self, shuffle: u32) -> ShuffleKey {
        let [a, b, c, d, e, f, ..] = self.game.to_le_bytes();
        let game_low = u32::from_le_bytes([a, b, c, d]);
        let [g, h] = self.origin.number().to_le_bytes();
        let origin_and_game_high = u32::from_le_bytes([e, f, g, h]);
        ShuffleKey(
            self.root
                .0
                .derive([shuffle, game_low, self.env, origin_and_game_high]),
        )
    }
}

/// A game number of 2^48 or more.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GameNumberTooLarge {
    game: u64,
}

impl fmt::Display for GameNumberTooLarge {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "game number {} is too large; the limit is {}",
            self.game,
            GameAddress::GAMES - 1
        )
    }
}

impl std::error::Error for GameNumberTooLarge {}

/// Hands out the game numbers of one environment and origin.
///
/// Nothing else should: two counters for the same root key, origin and
/// environment would deal the same games twice. An evaluation that looks at a
/// run several times keeps its counter from one look to the next.
#[derive(Debug, PartialEq, Eq)]
pub struct GameCounter {
    root: RootKey,
    origin: Origin,
    env: u32,
    next: u64,
}

impl GameCounter {
    /// A counter for a new run. The first game has number 0.
    ///
    /// `env` must be unique among the environments that share `root` and
    /// `origin`.
    pub fn new(root: RootKey, origin: Origin, env: u32) -> Self {
        Self::resume(root, origin, env, 0)
    }

    /// The counter of a run that was stopped, where `next` is the result of
    /// [`next_number`](Self::next_number) at that time.
    pub fn resume(root: RootKey, origin: Origin, env: u32, next: u64) -> Self {
        Self {
            root,
            origin,
            env,
            next,
        }
    }

    /// The number that the next game will get. A checkpoint stores it.
    pub fn next_number(&self) -> u64 {
        self.next
    }

    /// The address of the next game. It is used up, even if the game is never
    /// finished.
    pub fn next_game(&mut self) -> Result<GameAddress, GameNumberTooLarge> {
        let address = GameAddress::new(self.root, self.origin, self.env, self.next)?;
        self.next += 1;
        Ok(address)
    }
}
