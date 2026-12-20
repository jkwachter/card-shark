use std::fmt;

use rand_chacha::rand_core::{Rng, SeedableRng};
use rand_chacha::ChaCha20Rng;

/// A ChaCha20 key. Whoever knows one can compute cards, so it never appears in
/// a message or a log by accident.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Key(pub(super) [u32; 8]);

impl fmt::Debug for Key {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Key(not shown)")
    }
}

impl Key {
    /// The words of the blocks `[0, w13, w14, w15]`, `[1, w13, w14, w15]` and so
    /// on, one after the other, from word number `position`.
    ///
    /// The library counts blocks with 64 bits, in state words 12 and 13, and has
    /// a 64-bit stream number in words 14 and 15, lower half first.
    pub(super) fn words(self, position: u64, [w13, w14, w15]: [u32; 3]) -> ChaCha20Rng {
        let mut seed = [0; 32];
        for (bytes, word) in seed.as_chunks_mut().0.iter_mut().zip(self.0) {
            *bytes = word.to_le_bytes();
        }
        let mut words = ChaCha20Rng::from_seed(seed);
        words.set_stream(u64::from(w14) | u64::from(w15) << 32);
        words.set_word_pos((u128::from(w13) << 32) * 16 + u128::from(position));
        words
    }

    /// The first half of one block, as a new key.
    pub(super) fn derive(self, [w12, w13, w14, w15]: [u32; 4]) -> Key {
        let mut words = self.words(u64::from(w12) * 16, [w13, w14, w15]);
        Key(std::array::from_fn(|_| words.next_u32()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RFC 8439, section 2.3.2.
    #[test]
    fn the_block_function_matches_the_standard() {
        let bytes: [u8; 32] = std::array::from_fn(|i| u8::try_from(i).unwrap());
        let key = Key(std::array::from_fn(|i| {
            u32::from_le_bytes(bytes[4 * i..4 * i + 4].try_into().unwrap())
        }));
        let mut words = key.words(16, [0x0900_0000, 0x4a00_0000, 0]);
        let block: [u32; 16] = std::array::from_fn(|_| words.next_u32());
        #[rustfmt::skip]
        let expected = [
            0xe4e7_f110, 0x1559_3bd1, 0x1fdd_0f50, 0xc471_20a3,
            0xc7f4_d1c7, 0x0368_c033, 0x9aaa_2204, 0x4e6c_d4c3,
            0x4664_82d2, 0x09aa_9f07, 0x05d7_c214, 0xa202_8bd9,
            0xd19c_12b5, 0xb94e_16de, 0xe883_d0cb, 0x4e3c_50a2,
        ];
        assert_eq!(block, expected);
        assert_eq!(
            key.derive([1, 0x0900_0000, 0x4a00_0000, 0]).0,
            expected[..8]
        );
    }

    #[test]
    fn a_key_does_not_show_itself() {
        assert_eq!(format!("{:?}", Key([7; 8])), "Key(not shown)");
    }
}
