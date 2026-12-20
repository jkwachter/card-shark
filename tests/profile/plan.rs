//! What is played and when the engine is accused. All of it was fixed before
//! the first run. Changing a number here after a run needs new seeds too.

/// Every table plays the same number of games. Counting whatever is finished
/// when time is up would prefer short games.
pub const TABLES: u32 = 256;

/// In games for each table: about 10^5 together to find a planted fault, 10^6,
/// and 6 x 10^6.
pub const FAULTY: u64 = 391;
pub const ROUTINE: u64 = 3_908;
pub const REVIEW: u64 = 23_438;

pub struct Plan {
    /// For a routine run and for the review. If a test fails with the first seed,
    /// the second decides.
    pub routine: [u64; 2],
    pub review: [u64; 2],
    pub plays: Limits,
    pub histories: Limits,
}

/// Chi-square may be so large. A sound engine exceeds `first` once in 10,000
/// tests, and then `repeat` once in 1,000.
#[derive(Clone, Copy)]
pub struct Limits {
    pub categories: usize,
    pub first: f64,
    pub repeat: f64,
}

const fn limits(categories: usize, first: f64, repeat: f64) -> Limits {
    Limits {
        categories,
        first,
        repeat,
    }
}

/// The games have seeds of their own, because one seed gives related deals in
/// both.
pub const KUHN: Plan = Plan {
    routine: [3101, 3102],
    review: [4101, 4102],
    plays: limits(30, 66.15, 58.30),
    histories: limits(5, 23.51, 18.47),
};

pub const LEDUC: Plan = Plan {
    routine: [3201, 3202],
    review: [4201, 4202],
    plays: limits(5_520, 5_918.31, 5_849.37),
    histories: limits(49, 93.22, 84.04),
};
