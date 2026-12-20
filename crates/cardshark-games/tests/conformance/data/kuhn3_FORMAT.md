# Conformance data for three-player Kuhn

JSON Lines. The names belong to this data; an adapter maps them to the engine, and the data never changes to suit an engine. Order of lines and of legal actions has no meaning.

**Source:** Szafron, Gibson and Sturtevant, AAMAS 2013, section 2, Table 1, Tables 2 and 3. Where Figure 1 and the text differ (leaf `c43`), the text and equation (2) count.

**Seats** are 1 to 3, seat 1 acts first. **Cards** `J`, `Q`, `K`, `A` are the paper's 1 to 4 (KL-7). **Actions:** `check`, `bet`, and after a bet `fold`, `call`. **Returns** are net chips of seats 1 to 3.

| File | Lines | Content |
|---|---|---|
| `kuhn3_histories.jsonl` | 312 | Every finished game. `steps`: `[seat, action, legal actions]`. `end`: `showdown`, or `no_call` if nobody called the bet. `shown`: the seats whose card everybody sees at the end (KL-8); all other cards, the unseen fourth too, stay hidden from the other seats |
| `kuhn3_information_sets.jsonl` | 48 | `seat`, its `own` card, all `actions` so far, the `legal` ones |
| `kuhn3_values.jsonl` | 2 | `bet_or_call`: for seat and card, the probability of `bet` or `call` in the four `situations` (K check, B bet, F fold, C call; Table 1). `payoffs`: exact sums over all finished games. `reached`: how many games have a probability above 0 |
| `kuhn3_variants.jsonl` | 5 | Options that are playable, with what must follow from them, and options that are refused. `message_names`: words the refusal must contain. Options that are not given have their defaults: 2 players, 3 ranks |

Where the paper is silent, the lists follow our own choices:

- **KL-7:** the paper's cards 1 to 4 are called jack, queen, king and ace.
- **KL-8:** at a showdown, everybody still in the hand shows. A folded card and the card that was not dealt are never shown. If only one player is left, nobody shows.
- **KL-9:** there are more cards than players, so that one card stays unseen, as in both papers.

Not decided by any source here, so not in the data: more than three players, and three players with more than four ranks.
