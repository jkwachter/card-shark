# Conformance data for two-player Kuhn and Leduc

Plain JSON Lines, one object per line. The names below belong to this data. An adapter maps them to the engine under test; the data never changes to suit an engine.

**Seats** are 1 and 2; seat 1 acts first (Kuhn's player I, Southey's first player). **Returns** are net chips `[seat 1, seat 2]`, so a lost ante is -1.

**Cards.** Kuhn: `J`, `Q`, `K` are Kuhn's 1, 2, 3 (KL-5). Leduc: rank and suit, `Ja` to `Kb`. The papers name no suits; `a` and `b` are ours.

**Actions**

| Game | Name | Meaning |
|---|---|---|
| Kuhn | `pass` | Add nothing. After a bet this gives up the ante |
| Kuhn | `bet` | Add one chip. After a bet this matches it |
| Leduc | `fold` | Give up the pot |
| Leduc | `call` | Match the other player's total, possibly adding nothing |
| Leduc | `raise` | Match, then add 2 (round 1) or 4 (round 2). The opening bet is a raise |

## Files

- `*_histories.jsonl`: every terminal history. `steps` (Kuhn) or `rounds` (Leduc, one list per round) hold `[seat, action, legal actions]`. `chance` is the probability of the cards shown. `board` is null if the hand ended before it was dealt. Order of lines has no meaning; compare as sets. Legal actions are sets as well.
- `*_information_sets.jsonl`: `seat`, its `own` card, the `board`, the actions so far per round, and the legal actions.
- `*_scenarios.jsonl`: written by hand. Start from `deal` (and `board`), play `actions` in order, across rounds. Then every field of `expect` must hold:

| Field | Must hold |
|---|---|
| `returns` | The hand is over with these returns, and nobody may act |
| `to_act`, `legal` | This seat acts next, with exactly these actions |
| `rejected` | Each of these actions is refused, and the state is the same afterwards |
| `next_card` | The next event is a deal. It lists each possible card with its weight; only the ratio counts |
| `first_cards` | Every deal of private cards `[seat 1, seat 2]` has the same probability, and there are this many |
| `same_for`, `other` | The seat has the same information set here as in `other`, after the same actions |
| `differs_for`, `other` | The seat has a different information set here than in `other`, after the same actions |
| `paid` | Chips each seat has put into the pot so far |

  `cites` names the passage or the KL rule (the Product Owner's decisions where a paper is silent).
- `kuhn_value.json`: the published equilibrium strategies and the exact value -1/18.
