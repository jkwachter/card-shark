use std::collections::BTreeMap;

use super::*;

const W32: u64 = u32::MAX as u64;

/// Every word of a small width, through the function that the engine uses.
#[test]
fn every_result_is_equally_frequent() {
    for (largest, limit) in [(0xff, 255), (0xffff, 416)] {
        for n in 1..=limit {
            let mut times = vec![0; usize::try_from(n).unwrap()];
            let mut refused = 0;
            for x in 0..=largest {
                match accept(x, n, largest) {
                    Some(result) => times[usize::try_from(result).unwrap()] += 1,
                    None => refused += 1,
                }
            }
            let words = largest + 1;
            assert!(times.iter().all(|&t| t == words / n), "n = {n}");
            assert_eq!(refused, words % n);
        }
    }
}

#[test]
fn the_limit_is_right_at_full_width() {
    const SAMPLER: u64 = 84_478_098_072_866_400; // 39! / (13!)^3
    const M: u64 = u64::MAX;
    #[rustfmt::skip]
    let table = [
        // largest word, n, accepted words with results, refused words
        (W32, 1, vec![(0, 0), (W32, 0)], vec![]),
        (W32, 2, vec![(0, 0), (W32, 1)], vec![]),
        (W32, 4, vec![(0, 0), (W32, 3)], vec![]),
        (W32, 1 << 31, vec![(0, 0), (W32, (1 << 31) - 1)], vec![]),
        (W32, 416, vec![(0, 0), (4_294_967_039, 415)], vec![4_294_967_040, W32]),
        (W32, (1 << 31) + 1, vec![(1 << 31, 1 << 31)], vec![(1 << 31) + 1, W32]),
        (W32, W32, vec![(0, 0), (W32 - 1, W32 - 1)], vec![W32]),
        (M, 1, vec![(0, 0), (M, 0)], vec![]),
        (M, 3, vec![(0, 0), (M - 1, 2)], vec![M]),
        (M, SAMPLER, vec![(18_416_225_379_884_875_199, SAMPLER - 1)], vec![18_416_225_379_884_875_200, M]),
        (M, 1 << 63, vec![(0, 0), (M, (1 << 63) - 1)], vec![]),
    ];
    for (largest, n, accepted, refused) in table {
        for (x, result) in accepted {
            assert_eq!(accept(x, n, largest), Some(result), "{x}, n = {n}");
        }
        for x in refused {
            assert_eq!(accept(x, n, largest), None, "{x}, n = {n}");
        }
    }
}

#[test]
fn a_refused_word_leads_to_the_next_attempt() {
    let mut asked = vec![];
    let result = uniform(416, W32, |attempt| {
        asked.push(attempt);
        [W32, 4_294_967_040, 1000][usize::try_from(attempt).unwrap()]
    });
    assert_eq!((result, asked), (1000 % 416, vec![0, 1, 2]));
}

/// Deals `cards` cards in every way that the numbers below n allow, and counts
/// how often each order comes out. `copies` is the deck, as copies per type.
fn every_deal(copies: &[u32], cards: usize) -> BTreeMap<Vec<usize>, u32> {
    fn go(
        left: &mut [u32],
        cards: usize,
        dealt: &mut Vec<usize>,
        out: &mut BTreeMap<Vec<usize>, u32>,
    ) {
        if cards == 0 {
            *out.entry(dealt.clone()).or_default() += 1;
            return;
        }
        for r in 0..left.iter().sum() {
            let card = place(left.iter().copied(), r);
            left[card] -= 1;
            dealt.push(card);
            go(left, cards - 1, dealt, out);
            dealt.pop();
            left[card] += 1;
        }
    }
    let mut out = BTreeMap::new();
    go(&mut copies.to_vec(), cards, &mut vec![], &mut out);
    out
}

#[test]
fn every_deal_is_equally_likely() {
    // Deck, cards dealt, number of different deals. Two cards of three and three
    // of six are the deals of Kuhn and Leduc poker.
    for (types, cards, deals) in [(3, 2, 6), (6, 3, 120), (6, 6, 720)] {
        let all = every_deal(&vec![1; types], cards);
        assert_eq!(all.len(), deals);
        assert!(all.values().all(|&times| times == 1));
        for mut deal in all.into_keys() {
            deal.sort_unstable();
            deal.dedup();
            assert_eq!(deal.len(), cards, "a card was dealt twice");
        }
    }
}

/// A deck A A B C: a pair with one A can be dealt in two ways, because there are
/// two of them.
#[test]
fn equal_cards_count_as_often_as_they_are_there() {
    let (a, b, c) = (0, 1, 2);
    let expected = [
        ([a, a], 2),
        ([a, b], 2),
        ([a, c], 2),
        ([b, a], 2),
        ([b, c], 1),
        ([c, a], 2),
        ([c, b], 1),
    ];
    let expected = expected.map(|(deal, times)| (deal.to_vec(), times));
    assert_eq!(every_deal(&[2, 1, 1], 2), BTreeMap::from(expected));
}

#[test]
fn an_outcome_without_weight_never_comes() {
    let weights = [0, 2, 0, 1, 0];
    let places: Vec<_> = (0..3).map(|r| place(weights.into_iter(), r)).collect();
    assert_eq!(places, [1, 1, 3]);
}

#[test]
fn the_last_draw_is_the_last() {
    let mut next = u64::from(u32::MAX);
    assert_eq!(take_number(&mut next), u64::from(u32::MAX));
    assert!(std::panic::catch_unwind(move || take_number(&mut next)).is_err());
}
