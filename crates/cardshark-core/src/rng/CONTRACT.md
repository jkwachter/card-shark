# Random-number contract, number 1

This text alone decides which cards a seed deals. Anyone can write a second
program from it and get the same deals, on any system and with any number of
threads. It is part of cardshark's versioned interface: a change to anything but
the two lists marked *may grow* needs contract number 2 and a new major version
of cardshark.

## Notation

- Every value is a whole number from 0 up. `a div b` rounds down and `a mod b`
  is the rest.
- `B(key, [w12, w13, w14, w15])` is the ChaCha20 block function of
  [RFC 8439, section 2.3](https://www.rfc-editor.org/rfc/rfc8439#section-2.3):
  20 rounds, a key of 8 words, and the four words given here in places 12 to 15
  of the state. A word has 32 bits. The result is `out[0]` to `out[15]`: the 16
  words of the state after the final addition, before they are turned into bytes.
- `[a .. b]` includes both ends.

## 1. Root key

A seed is a number below 2^64. It gives the root key

```text
K = [seed mod 2^32, seed div 2^32, 0, 0, 0, 0, 0, 0]
```

The lobby does not use seeds. **Every match gets a new root key:** 32 secret bytes
from the operating system, read as 8 words, each with its lowest byte first. A
match is everything that is played at one table until its final result stands,
whether that takes one hand or many; a rematch is a new match. Its address has
`env` = 0 and `game` = 0, and its shuffles, as section 2 defines them, are
numbered from 0. So the cards of one match say nothing about those of another, at
one table or at several. Sections 7 and 8 are not about the lobby.

## 2. Shuffle key

Every time cards are shuffled, a new shuffle key is used: for one hand of poker
with all its later cards, one board of bridge, or one shoe.

```text
S = out[0 .. 7] of B(K, [shuffle, game mod 2^32, env, origin × 2^16 + game div 2^32])
```

| Field | Range | Meaning |
|---|---|---|
| `shuffle` | below 2^32 | Number of the shuffle within the game, from 0 |
| `game` | below 2^48 | Number of the game, see section 7. A match of several hands is one game |
| `env` | below 2^32 | Number of the environment, see section 7 |
| `origin` | 1 to 2^16 − 1 | What the game is for: 1 training, 2 evaluation, 3 benchmark, 4 lobby, 5 test, 6 solver. *This list may grow* |

## 3. A uniform number below n

Every draw has a number d, and turns one word x of w bits into a number from 0 to
n − 1. *Uniform* means that each of these n numbers is equally likely.

- If `x < (2^w div n) × n`, the result is `x mod n`. The limit on the right can
  be 2^w itself, which does not fit into w bits; then every x is accepted.
- Otherwise x is refused, and the same draw is repeated with the next attempt.
  Attempts are numbered from 0. Other draws do not change.

## 4. Dealing cards

Draw d of a shuffle, attempt a, with w = 32 and n from 1 to 2^32 − 1:

```text
x = out[d mod 16] of B(S, [d div 16, a, 0, 0])
```

Draws are numbered from 0 within a shuffle, up to 2^32 − 1. Each event of chance
takes the next number, even if only one outcome is possible.

**A card.** n is the number of cards left, and r the result. The card dealt is
the one at place r, counted from 0, among the cards left, in the order of the
deck. Cards that are equal stand side by side.

| Deck | Order |
|---|---|
| `kuhn-3`, version 1 | J Q K |
| `leduc-6`, version 1 | Jh Js Qh Qs Kh Ks |
| `french-52`, version 1 | 2c 2d 2h 2s, then in the same way the four cards of each of 3 4 5 6 7 8 9 T J Q K A |

Every other deck states its order in its definition.

**Any other event of chance** has outcomes with whole weights in a fixed order.
n is the sum of the weights. The outcome is the first one for which the sum of
its own weight and all weights before it is greater than r. Dealing a card is
the same rule, with the number of copies left as weight.

## 5. Who gets the card

| Game | Draws, in this order |
|---|---|
| Kuhn poker, two players | seat 0, seat 1 |
| Leduc hold'em, two players | seat 0, seat 1, board |

Every other game states its order in its rules.

## 6. Numbers for agents and samplers

Nobody but the dealer draws from S as in section 4. Others get a key of their own
for each decision:

```text
D = out[0 .. 7] of B(S, [k, seat, 0, purpose])
```

| Field | Range | Meaning |
|---|---|---|
| `k` | below 2^32 | How many actions this seat has decided before, in this shuffle. A player who decides for another hand, as the declarer in bridge does for dummy, counts those too. If one choice is made in several steps, each step is an action |
| `seat` | below 2^32 | The seat that decides |
| `purpose` | 1 to 2^32 − 1 | Who draws: 1 the agent, 2 a sampler of hidden cards. *This list may grow* |

Draw d, attempt a, with w = 64 and n from 1 to 2^63:

```text
o = B(D, [d div 8, a, world, 0])
j = 2 × (d mod 8)
x = o[j] + 2^32 × o[j + 1]
```

- d starts at 0 for every D and every world, and stays below 2^32.
- An agent uses world 0.
- A sampler uses one world for each deal that it makes up. Worlds are numbered
  from 0, below 2^32, through all calls within one decision. So two calls for 3
  and 5 worlds give the same as one call for 8.
- An agent is given D and never S, K or the seed, because those would show it the
  cards. What a program library makes of D is outside this contract.

## 7. Who counts games

An environment has one counter for each origin. It starts at 0.

| Event | Effect |
|---|---|
| A game starts | It takes the number on the counter, and the counter goes up by 1. It does not matter whether the game is ever finished |
| An environment is made with a seed | Nothing yet. Its origin is training, unless another one is named |
| Reset without a seed | The next game starts |
| Reset with a seed | New root key, all counters of this environment back to 0, then the next game starts. The same seed again therefore repeats the same games |
| No seed is given | The operating system supplies a 64-bit seed, which is recorded |
| A run is evaluated again | The counter of the origin "evaluation" goes on. It never goes back to 0 within a run |
| A checkpoint is made | It holds the counters, and the numbers of unfinished games |
| A set of mirrored games is played: the same cards, with the players in other seats | The whole set takes **one** number, and all its games use the same address. The games of a set differ in who sits where, and in nothing else |

**Environment numbers** are unique for a root key and origin. An environment that
runs on another computer gets a number from a range of its own and keeps it, so
moving it does not change its cards.

## 8. One seed or many

- **One seed for N environments:** environment i has that seed and `env` = i, for
  i from 0 to N − 1, unless a range of other numbers was assigned.
- **A list of N seeds:** environment i has seed i of the list and `env` = 0. It
  plays the same games as a single environment with that seed. A list in which a
  seed appears twice is an error.

## 9. Errors

A value outside its range is an error. It is never cut short, and no counter
starts again from 0 by itself.

## What follows, and may surprise

- **The same seed gives related deals in different games,** because the address
  does not contain the name of the game.
- **A separate evaluation with the seed of the training run** starts at game 0 of
  origin 2. It therefore repeats the deals on which that run was judged, and
  perhaps stopped. For an independent judgement, use another seed.
- **In a set of mirrored games,** the agents that sit in one seat also draw the
  same numbers, as long as they have made equally many decisions.
- **The deals are as fair as ChaCha20 is uniform.** If all its words are equally
  likely, sections 3 and 4 give every order of the cards the same chance.

## A worked example

Leduc hold'em with seed 4294967303 = 2^32 + 7, origin 1, env 3, game 21, shuffle 1. The keys
are written as hexadecimal numbers, one for each word.

```text
K =  00000007 00000001 00000000 00000000
     00000000 00000000 00000000 00000000
S =  9e19f602 7e951699 c3f441ab a50308ef
     81e96377 18267db8 431c2ba0 54299462
```

| Draw | For | Word x | n | r | Card |
|---|---|---|---|---|---|
| 0 | seat 0 | 920929903 | 6 | 1 | Js |
| 1 | seat 1 | 1949225583 | 5 | 3 | Kh |
| 2 | board | 2490716114 | 4 | 2 | Qs |

More deals to compare with are in `crates/cardshark-games/tests/deals.v1.txt`.
