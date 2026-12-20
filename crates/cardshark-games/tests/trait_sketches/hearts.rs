//! Hearts with its pass. Returns are minus the points taken in this hand.

use cardshark_core::cards::{CardType, Deck};
use cardshark_core::game::*;
use cardshark_core::view::{EventHead, EventKind, Knowledge, SeatView, ViewWriter, Viewer};
use cardshark_games::decks::french_52;

use crate::bits;

const STOCK: usize = 4;
const PLAYED: usize = 5;
const PASS: EventKind = EventKind::Named(0);
const PLAY: EventKind = EventKind::Named(1);
const QUEEN_OF_SPADES: usize = 43;
const HEARTS: u64 = 0x4444_4444_4444_4444;

pub struct Hearts {
    deck: Deck,
    cards: Vec<CardType>,
    names: Names,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct State {
    /// The number of this hand from 1, and the scores.
    carried: [i64; 5],
    dealt: [u64; 4],
    hand: [u64; 4],
    /// What each seat passes, also while it is still choosing.
    picked: [u64; 4],
    cards_dealt: usize,
    passing: bool,
    plays: [(u8, u8); 52],
    played: usize,
    /// Who leads the present trick.
    leader: usize,
    points: [i64; 4],
}

impl Hearts {
    pub fn new() -> Hearts {
        let deck = french_52();
        let text = |words: &[&str]| words.iter().map(|&word| word.to_owned()).collect();
        Hearts {
            cards: deck.card_types().collect(),
            deck,
            names: Names {
                places: text(&["hand 0", "hand 1", "hand 2", "hand 3", "stock", "played"]),
                events: text(&["pass", "play"]),
                facts: text(&["hearts are broken"]),
                carried_in: text(&["hand number", "score 0", "score 1", "score 2", "score 3"]),
            },
        }
    }

    fn list(&self, set: u64) -> impl Iterator<Item = CardType> + '_ {
        bits(set).map(|i| self.cards[i])
    }
}

impl State {
    /// How many seats to the left the cards go. 0 if nobody passes.
    fn shift(&self) -> usize {
        [0, 1, 3, 2][usize::try_from(self.carried[0] % 4).unwrap()]
    }

    fn plays(&self) -> &[(u8, u8)] {
        &self.plays[..self.played]
    }

    fn find_leader(&mut self) {
        self.leader = (0..4).find(|&seat| self.hand[seat] & 1 == 1).unwrap();
    }

    fn pass_on(&mut self) {
        for seat in 0..4 {
            self.hand[seat] &= !self.picked[seat];
        }
        for seat in 0..4 {
            self.hand[(seat + self.shift()) % 4] |= self.picked[seat];
        }
        self.passing = false;
        self.find_leader();
    }

    fn play(&mut self, seat: usize, card: usize) {
        self.hand[seat] &= !(1 << card);
        self.plays[self.played] = (u8::try_from(seat).unwrap(), u8::try_from(card).unwrap());
        self.played += 1;
        if self.played.is_multiple_of(4) {
            let trick = &self.plays[self.played - 4..self.played];
            let led = trick[0].1 % 4;
            let winner = trick
                .iter()
                .filter(|play| play.1 % 4 == led)
                .max_by_key(|play| play.1)
                .unwrap();
            let points = trick.iter().map(|play| match usize::from(play.1) {
                QUEEN_OF_SPADES => 13,
                card => i64::from(card % 4 == 2),
            });
            self.leader = usize::from(winner.0);
            self.points[self.leader] += points.sum::<i64>();
        }
    }
}

/// The cards of a hand that may be played. `trick` holds the cards already in
/// the present trick.
fn playable(hand: u64, played: usize, trick: &[usize], broken: bool) -> u64 {
    let or = |some: u64, all: u64| if some == 0 { all } else { some };
    match trick.first() {
        None if played == 0 => hand & 1,
        None if broken => hand,
        None => or(hand & !HEARTS, hand),
        Some(led) => {
            let follow = hand & (0x1111_1111_1111_1111 << (led % 4));
            let harmless = hand & !HEARTS & !(1 << QUEEN_OF_SPADES);
            // No points in the first trick. The real game will make this an option.
            let discard = if played < 4 { or(harmless, hand) } else { hand };
            or(follow, discard)
        }
    }
}

impl Game for Hearts {
    type State = State;
    type Undo = State;

    fn deck(&self) -> &Deck {
        &self.deck
    }
    fn seats(&self) -> usize {
        4
    }
    fn action_count(&self) -> usize {
        52
    }
    fn names(&self) -> &Names {
        &self.names
    }

    fn start(&self, carried: &[i64]) -> Result<State, CarriedInError> {
        match <[i64; 5]>::try_from(carried) {
            Ok(carried) if carried[0] > 0 => Ok(State {
                carried,
                dealt: [0; 4],
                hand: [0; 4],
                picked: [0; 4],
                cards_dealt: 0,
                passing: carried[0] % 4 != 0,
                plays: [(0, 0); 52],
                played: 0,
                leader: 0,
                points: [0; 4],
            }),
            _ => Err(CarriedInError(
                "needs the number of the hand, from 1, and four scores".into(),
            )),
        }
    }

    fn node(&self, state: &State) -> Node {
        if state.cards_dealt < 52 {
            Node::Chance
        } else if state.passing {
            let owes = |&seat: &usize| state.picked[seat].count_ones() < 3;
            Node::Decision((0..4).filter(owes).map(Seat::new).collect())
        } else if state.played < 52 {
            Node::Decision(Seat::new((state.leader + state.played % 4) % 4).into())
        } else {
            Node::Terminal
        }
    }

    fn outcomes(&self, state: &State, mut each: impl FnMut(Action, u32)) {
        let gone = state.dealt.iter().fold(0, |all, hand| all | hand);
        self.list(!gone & ((1 << 52) - 1))
            .for_each(|card| each(Action::card(card), 1));
    }

    fn apply(&self, state: &mut State, by: Actor, action: Action) -> Result<State, Illegal> {
        let before = *state;
        let (card, node) = (action.index(), self.node(state));
        let legal = match (by, node) {
            (Actor::Chance, Node::Chance) => {
                card < 52 && state.dealt.iter().all(|hand| hand >> card & 1 == 0)
            }
            (Actor::Seat(seat), Node::Decision(seats)) if seats.contains(seat) && card < 52 => {
                let hand = state.hand[seat.index()];
                let allowed = if state.passing {
                    hand & !state.picked[seat.index()]
                } else {
                    let trick: Vec<usize> = trick(state.plays()).collect();
                    let broken = state.plays().iter().any(|play| play.1 % 4 == 2);
                    playable(hand, state.played, &trick, broken)
                };
                allowed >> card & 1 == 1
            }
            _ => false,
        };
        if !legal {
            return Err(Illegal { by, action });
        }
        match by {
            Actor::Chance => {
                let seat = state.cards_dealt % 4;
                state.dealt[seat] |= 1 << card;
                state.hand[seat] |= 1 << card;
                state.cards_dealt += 1;
                if state.cards_dealt == 52 && !state.passing {
                    state.find_leader();
                }
            }
            Actor::Seat(seat) if state.passing => {
                state.picked[seat.index()] |= 1 << card;
                if state.picked.iter().all(|picked| picked.count_ones() == 3) {
                    state.pass_on();
                }
            }
            Actor::Seat(seat) => state.play(seat.index(), card),
        }
        Ok(before)
    }

    fn undo(&self, state: &mut State, undo: State) {
        *state = undo;
    }

    fn returns(&self, state: &State, out: &mut [i64]) {
        for (out, points) in out.iter_mut().zip(state.points) {
            *out = -points;
        }
    }

    fn view(&self, state: &State, viewer: Viewer, out: &mut ViewWriter<'_>) {
        let own = |seat: usize| viewer == Viewer::Seat(Seat::new(seat));
        let count = |set: u64| usize::try_from(set.count_ones()).unwrap();
        out.carried_in(&state.carried);
        for (seat, &cards) in state.hand.iter().enumerate() {
            let (shown, hidden) = if own(seat) {
                (cards, 0)
            } else {
                (0, count(cards))
            };
            out.place(Place::new(seat), self.list(shown), hidden);
        }
        out.place(Place::new(STOCK), [], 52 - state.cards_dealt);
        out.place(
            Place::new(PLAYED),
            state
                .plays()
                .iter()
                .map(|play| self.cards[usize::from(play.1)]),
            0,
        );
        for (seat, &cards) in state.dealt.iter().enumerate() {
            let (shown, hidden) = if own(seat) {
                (cards, 0)
            } else {
                (0, count(cards))
            };
            out.dealt(Place::new(seat), self.list(shown), hidden);
        }
        if state.cards_dealt == 52 && !state.passing && state.shift() > 0 {
            for giver in 0..4 {
                let receiver = (giver + state.shift()) % 4;
                let (shown, hidden) = if own(giver) || own(receiver) {
                    (state.picked[giver], 0)
                } else {
                    (0, 3)
                };
                let head = EventHead {
                    decided_by: Some(Seat::new(giver)),
                    from: Some(Place::new(giver)),
                    to: Some(Place::new(receiver)),
                    ..EventHead::new(PASS)
                };
                out.event(head, self.list(shown), hidden);
            }
        }
        for &(seat, card) in state.plays() {
            let head = EventHead {
                decided_by: Some(Seat::new(seat.into())),
                from: Some(Place::new(seat.into())),
                to: Some(Place::new(PLAYED)),
                action: Some(Action::new(card.into())),
                ..EventHead::new(PLAY)
            };
            out.event(head, [self.cards[usize::from(card)]], 0);
        }
        if let (true, Viewer::Seat(seat)) = (state.passing, viewer) {
            let picked = state.picked[seat.index()];
            match count(picked) {
                3 => out.committed(self.list(picked)),
                n if state.cards_dealt == 52 => out.picks(self.list(picked), 3 - n),
                _ => {}
            }
        }
    }

    fn facts(&self, known: &Knowledge, out: &mut Vec<i64>) {
        let mut played = known.place(Place::new(PLAYED)).shown.iter();
        out.push(i64::from(played.any(|card| card.index() % 4 == 2)));
    }

    fn mask(&self, view: &SeatView, out: &mut Mask) {
        let known = view.knowledge();
        let Viewer::Seat(seat) = known.viewer() else {
            return;
        };
        let set = |cards: &[CardType]| cards.iter().fold(0u64, |set, card| set | 1 << card.index());
        let hand = set(known.place(Place::hand_of(seat)).shown);
        let passes = known.carried_in()[0] % 4 != 0;
        let allowed = if passes
            && known
                .events()
                .all(|event| event.head.kind == EventKind::Dealt)
        {
            hand & !set(known.picks())
        } else {
            let plays: Vec<(u8, u8)> = known
                .events()
                .filter(|event| event.head.kind == PLAY)
                .map(|event| (0, u8::try_from(event.cards.shown[0].index()).unwrap()))
                .collect();
            let trick: Vec<usize> = trick(&plays).collect();
            playable(hand, plays.len(), &trick, known.facts()[0] == 1)
        };
        bits(allowed).for_each(|card| out.insert(Action::new(card)));
    }

    fn action_name(&self, _by: Actor, action: Action, out: &mut String) {
        out.push_str(self.deck.label(self.cards[action.index()]).name());
    }
}

/// The cards in the present trick.
fn trick(plays: &[(u8, u8)]) -> impl Iterator<Item = usize> + '_ {
    plays[plays.len() - plays.len() % 4..]
        .iter()
        .map(|play| play.1.into())
}
