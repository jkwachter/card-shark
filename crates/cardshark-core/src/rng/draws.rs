use rand_chacha::rand_core::Rng;
use rand_chacha::ChaCha20Rng;

use super::cipher::Key;

/// The key of one shuffle: of one hand of poker, one board of bridge, one shoe.
/// It is as secret as the cards.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShuffleKey(pub(super) Key);

impl ShuffleKey {
    /// The draws of the dealer, from the first one.
    pub fn draws(self) -> ShuffleDraws {
        ShuffleDraws {
            key: self.0,
            words: self.0.words(0, [0; 3]),
            next: 0,
        }
    }

    /// The draws of a player for one decision. `decided` is how many actions
    /// this seat has decided before, in this shuffle.
    pub fn agent(self, seat: u32, decided: u32) -> DecisionDraws {
        DecisionDraws::new(self.decision(seat, decided, 1), 0)
    }

    /// The key for a sampler that makes up hidden cards for one decision.
    /// `decided` is how many actions this seat has decided before, in this
    /// shuffle.
    pub fn sampler(self, seat: u32, decided: u32) -> SamplerKey {
        SamplerKey(self.decision(seat, decided, 2))
    }

    /// The purposes are part of the contract: 1 agent, 2 sampler. 0 is the dealer.
    fn decision(self, seat: u32, decided: u32, purpose: u32) -> Key {
        self.0.derive([decided, seat, 0, purpose])
    }
}

/// What a sampler draws from for one decision.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SamplerKey(Key);

impl SamplerKey {
    /// The draws for one made-up deal. Number the worlds from 0 and go on
    /// through all calls for the same decision; a number used twice gives the
    /// same world twice.
    pub fn world(self, world: u32) -> DecisionDraws {
        DecisionDraws::new(self.0, world)
    }
}

/// The random events of one shuffle, one after the other.
#[derive(Clone, Debug)]
pub struct ShuffleDraws {
    key: Key,
    /// Stands at the first attempt of draw `next`.
    words: ChaCha20Rng,
    next: u64,
}

impl ShuffleDraws {
    /// Draws one of several outcomes and returns its place in the list. Each is
    /// as likely as its weight says. To deal a card, give the number of copies
    /// left of each card type, in the order of the deck.
    ///
    /// Panics if the sum of the weights is 0 or above 2^32 - 1.
    pub fn choose<W>(&mut self, weights: W) -> usize
    where
        W: IntoIterator<Item = u32, IntoIter: Clone>,
    {
        let weights = weights.into_iter();
        let total = weights
            .clone()
            .try_fold(0, u32::checked_add)
            .expect("the sum of the weights must be below 2^32");
        place(weights, self.below(total))
    }

    /// A uniform number: each of 0 to `n` - 1 is equally likely.
    ///
    /// Panics if `n` is 0.
    pub fn below(&mut self, n: u32) -> u32 {
        let draw = take_number(&mut self.next);
        let first = self.words.next_u32();
        let result = uniform(u64::from(n), u64::from(u32::MAX), |attempt| {
            u64::from(match attempt {
                0 => first,
                _ => self.key.words(draw, [attempt, 0, 0]).next_u32(),
            })
        });
        u32::try_from(result).expect("it is below n")
    }
}

/// The random numbers of an agent or a sampler, one after the other.
#[derive(Clone, Debug)]
pub struct DecisionDraws {
    key: Key,
    world: u32,
    /// Stands at the first attempt of draw `next`.
    words: ChaCha20Rng,
    next: u64,
}

impl DecisionDraws {
    fn new(key: Key, world: u32) -> Self {
        Self {
            key,
            world,
            words: key.words(0, [0, world, 0]),
            next: 0,
        }
    }

    /// A uniform number: each of 0 to `n` - 1 is equally likely.
    ///
    /// Panics if `n` is 0 or above 2^63.
    pub fn below(&mut self, n: u64) -> u64 {
        assert!(n <= 1 << 63, "{n} is above 2^63");
        let draw = take_number(&mut self.next);
        let first = self.words.next_u64();
        uniform(n, u64::MAX, |attempt| match attempt {
            0 => first,
            _ => self
                .key
                .words(draw * 2, [attempt, self.world, 0])
                .next_u64(),
        })
    }
}

/// The number of this draw. They end at 2^32 - 1.
fn take_number(next: &mut u64) -> u64 {
    let draw = *next;
    assert!(draw <= u64::from(u32::MAX), "no more than 2^32 draws");
    *next += 1;
    draw
}

/// Section 3 of the contract. `word` gives the word of each attempt, and
/// `largest` is the largest word there is: 2^w - 1.
fn uniform(n: u64, largest: u64, mut word: impl FnMut(u32) -> u64) -> u64 {
    assert!(n > 0, "there is no number below 0");
    let mut attempt = 0;
    loop {
        if let Some(result) = accept(word(attempt), n, largest) {
            return result;
        }
        attempt += 1;
    }
}

/// `x mod n`, or `None` if x is refused, because it is one of the last
/// `2^w mod n` words.
fn accept(x: u64, n: u64, largest: u64) -> Option<u64> {
    // Fewer than n words are refused, so most need no second division.
    let accepted = x <= largest - n || x <= largest - (largest % n + 1) % n;
    accepted.then(|| x % n)
}

/// The first place where the running sum of the weights is greater than `r`.
fn place(weights: impl Iterator<Item = u32>, r: u32) -> usize {
    let mut sum = 0;
    for (i, weight) in weights.enumerate() {
        sum += weight;
        if sum > r {
            return i;
        }
    }
    unreachable!("r is below the sum of the weights")
}

#[cfg(test)]
mod tests;
