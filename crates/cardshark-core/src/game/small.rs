use std::fmt;

use crate::cards::CardType;

/// A player's position at the table, from 0.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Seat(u8);

impl Seat {
    /// The most seats a game can have.
    pub const LIMIT: usize = 32;

    /// # Panics
    /// If `index` is not below [`Seat::LIMIT`].
    pub fn new(index: usize) -> Seat {
        assert!(index < Seat::LIMIT, "there is no seat {index}");
        Seat(u8::try_from(index).expect("below the limit"))
    }

    pub fn index(self) -> usize {
        usize::from(self.0)
    }
}

/// A set of seats.
#[derive(Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct SeatSet(u32);

impl SeatSet {
    pub const EMPTY: SeatSet = SeatSet(0);

    pub fn insert(&mut self, seat: Seat) {
        self.0 |= 1 << seat.0;
    }

    pub fn contains(self, seat: Seat) -> bool {
        self.0 >> seat.0 & 1 == 1
    }

    pub fn is_empty(self) -> bool {
        self.0 == 0
    }

    /// The seats, lowest first.
    pub fn iter(self) -> impl Iterator<Item = Seat> {
        (0..Seat::LIMIT)
            .map(Seat::new)
            .filter(move |&seat| self.contains(seat))
    }
}

impl From<Seat> for SeatSet {
    fn from(seat: Seat) -> SeatSet {
        SeatSet(1 << seat.0)
    }
}

impl FromIterator<Seat> for SeatSet {
    fn from_iter<I: IntoIterator<Item = Seat>>(seats: I) -> SeatSet {
        let mut set = SeatSet::EMPTY;
        seats.into_iter().for_each(|seat| set.insert(seat));
        set
    }
}

impl fmt::Debug for SeatSet {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_set().entries(self.iter().map(Seat::index)).finish()
    }
}

/// Somewhere cards can lie. [`Names::places`](super::Names::places) says where.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Place(u8);

impl Place {
    /// The most places a game can have.
    pub const LIMIT: usize = 255;

    /// # Panics
    /// If `index` is not below [`Place::LIMIT`].
    pub fn new(index: usize) -> Place {
        assert!(index < Place::LIMIT, "there is no place {index}");
        Place(u8::try_from(index).expect("below the limit"))
    }

    /// The seat's own hand.
    pub fn hand_of(seat: Seat) -> Place {
        Place(seat.0)
    }

    pub fn index(self) -> usize {
        usize::from(self.0)
    }
}

/// One of the things an [`Actor`](super::Actor) can do, as a small number.
/// Chance and the seats number their actions separately.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Action(u16);

impl Action {
    /// The most actions a game can have.
    pub const LIMIT: usize = 65_535;

    /// # Panics
    /// If `index` is not below [`Action::LIMIT`].
    pub fn new(index: usize) -> Action {
        assert!(index < Action::LIMIT, "there is no action {index}");
        Action(u16::try_from(index).expect("below the limit"))
    }

    /// The action that deals or plays this card, where actions are numbered
    /// like card types.
    pub fn card(card: CardType) -> Action {
        Action::new(card.index())
    }

    pub fn index(self) -> usize {
        usize::from(self.0)
    }
}

/// A set of actions. It keeps its memory when it is used again.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Mask {
    words: Vec<u64>,
    len: usize,
}

impl Mask {
    pub fn new() -> Mask {
        Mask::default()
    }

    /// Makes the mask empty, with room for actions below `len`.
    pub fn reset(&mut self, len: usize) {
        self.words.clear();
        self.words.resize(len.div_ceil(64), 0);
        self.len = len;
    }

    /// The number of actions that could be in it.
    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.words.iter().all(|&word| word == 0)
    }

    /// The number of actions in it.
    pub fn count(&self) -> usize {
        let ones = |word: &u64| usize::try_from(word.count_ones()).expect("at most 64");
        self.words.iter().map(ones).sum()
    }

    /// # Panics
    /// If the game has no such action.
    pub fn insert(&mut self, action: Action) {
        let i = action.index();
        assert!(i < self.len, "action {i} of {}", self.len);
        self.words[i / 64] |= 1 << (i % 64);
    }

    pub fn contains(&self, action: Action) -> bool {
        let i = action.index();
        i < self.len && self.words[i / 64] >> (i % 64) & 1 == 1
    }

    /// The actions in it, lowest first.
    pub fn iter(&self) -> impl Iterator<Item = Action> + '_ {
        self.words.iter().enumerate().flat_map(|(i, &word)| {
            let mut left = word;
            std::iter::from_fn(move || {
                let lowest = usize::try_from(left.trailing_zeros()).expect("at most 64");
                left &= left.checked_sub(1)?; // takes the lowest one out
                Some(Action::new(i * 64 + lowest))
            })
        })
    }
}
