//! Contract bridge with auction and dummy. Returns count tricks, not points.

use cardshark_core::cards::{CardType, Deck};
use cardshark_core::game::*;
use cardshark_core::view::{EventHead, EventKind, SeatView, ViewWriter, Viewer};
use cardshark_games::decks::french_52;

use crate::bits;

// Actions: the 52 cards, then the calls.
pub const PASS: usize = 52;
const DOUBLE: usize = 53;
const REDOUBLE: usize = 54;
/// One club. Then 1♦, 1♥, 1♠, 1NT, 2♣ and so on.
pub const BID: usize = 55;
const ACTIONS: usize = BID + 35;
const MOST_CALLS: usize = 319;

const STOCK: usize = 4;
const PLAYED: usize = 5;
const CALL: EventKind = EventKind::Named(0);
const PLAY: EventKind = EventKind::Named(1);
const DUMMY_SHOWN: EventKind = EventKind::Named(2);

pub struct Bridge {
    deck: Deck,
    cards: Vec<CardType>,
    names: Names,
    /// Planted: dummy's cards lie open, but no event reports them.
    pub dummy_is_silent: bool,
    /// Planted: every view shows zeros instead of the carried-in numbers.
    pub carried_in_is_silent: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct State {
    /// Board, dealer (0 is north), and who is vulnerable.
    carried: [i64; 3],
    dealt: [u64; 4],
    hand: [u64; 4],
    cards_dealt: usize,
    calls: [usize; MOST_CALLS],
    called: usize,
    contract: Option<Contract>,
    /// The hand each card came from, and the card.
    plays: [(u8, u8); 52],
    played: usize,
    leader: usize,
    tricks: [i64; 2],
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Contract {
    declarer: usize,
    /// 0 to 3 for a trump suit, 4 for none.
    strain: usize,
}

impl Contract {
    fn dummy(self) -> usize {
        (self.declarer + 2) % 4
    }
}

/// What the calls so far add up to.
struct Auction {
    over: bool,
    contract: Option<Contract>,
    highest: usize,
    /// Whether the last call other than pass came from the other side, and what
    /// it was.
    by_opponents: bool,
    last: usize,
}

fn auction(dealer: usize, calls: &[usize]) -> Auction {
    let passes = calls.iter().rev().take_while(|&&call| call == PASS).count();
    let last = calls.len() - passes;
    let highest = calls.iter().rposition(|&call| call >= BID);
    let contract = highest.map(|at| {
        let strain = |call: usize| (call - BID) % 5;
        let first = (at % 2..=at)
            .step_by(2)
            .find(|&i| calls[i] >= BID && strain(calls[i]) == strain(calls[at]));
        Contract {
            declarer: (dealer + first.unwrap()) % 4,
            strain: strain(calls[at]),
        }
    });
    Auction {
        over: passes >= 3 && calls.len() > 3,
        contract,
        highest: highest.map_or(0, |at| calls[at]),
        by_opponents: passes % 2 == 0,
        last: if last > 0 { calls[last - 1] } else { PASS },
    }
}

impl Auction {
    fn allows(&self, call: usize) -> bool {
        match call {
            PASS => true,
            DOUBLE => self.last >= BID && self.by_opponents,
            REDOUBLE => self.last == DOUBLE && self.by_opponents,
            _ => (BID..ACTIONS).contains(&call) && call > self.highest,
        }
    }
}

fn following(hand: u64, led: Option<usize>) -> u64 {
    let same = led.map_or(0, |led| hand & (0x1111_1111_1111_1111 << (led % 4)));
    if same == 0 {
        hand
    } else {
        same
    }
}

impl Bridge {
    pub fn new() -> Bridge {
        let deck = french_52();
        let text = |words: &[&str]| words.iter().map(|&word| word.to_owned()).collect();
        Bridge {
            cards: deck.card_types().collect(),
            deck,
            dummy_is_silent: false,
            carried_in_is_silent: false,
            names: Names {
                places: text(&["north", "east", "south", "west", "stock", "played"]),
                events: text(&["call", "play", "dummy shown"]),
                facts: vec![],
                carried_in: text(&["board", "dealer", "vulnerable"]),
            },
        }
    }

    fn list(&self, set: u64) -> impl Iterator<Item = CardType> + '_ {
        bits(set).map(|i| self.cards[i])
    }
}

impl State {
    fn dealer(&self) -> usize {
        usize::try_from(self.carried[1]).unwrap()
    }

    fn calls(&self) -> &[usize] {
        &self.calls[..self.called]
    }

    fn next_hand(&self) -> usize {
        (self.leader + self.played % 4) % 4
    }

    fn led(&self) -> Option<usize> {
        (!self.played.is_multiple_of(4)).then(|| self.plays[self.played - self.played % 4].1.into())
    }

    fn play(&mut self, contract: Contract, from: usize, card: usize) {
        self.hand[from] &= !(1 << card);
        self.plays[self.played] = (u8::try_from(from).unwrap(), u8::try_from(card).unwrap());
        self.played += 1;
        if self.played.is_multiple_of(4) {
            let trick = &self.plays[self.played - 4..self.played];
            let led = trick[0].1 % 4;
            let strength = |play: &&(u8, u8)| {
                let suit = play.1 % 4;
                (usize::from(suit) == contract.strain, suit == led, play.1)
            };
            self.leader = trick.iter().max_by_key(strength).unwrap().0.into();
            self.tricks[self.leader % 2] += 1;
        }
    }
}

impl Game for Bridge {
    type State = State;
    type Undo = State;

    fn deck(&self) -> &Deck {
        &self.deck
    }
    fn seats(&self) -> usize {
        4
    }
    fn action_count(&self) -> usize {
        ACTIONS
    }
    fn names(&self) -> &Names {
        &self.names
    }

    fn start(&self, carried: &[i64]) -> Result<State, CarriedInError> {
        match <[i64; 3]>::try_from(carried) {
            Ok(carried) if (0..4).contains(&carried[1]) => Ok(State {
                carried,
                dealt: [0; 4],
                hand: [0; 4],
                cards_dealt: 0,
                calls: [0; MOST_CALLS],
                called: 0,
                contract: None,
                plays: [(0, 0); 52],
                played: 0,
                leader: 0,
                tricks: [0; 2],
            }),
            _ => Err(CarriedInError(
                "needs board, dealer from 0 to 3, and vulnerability".into(),
            )),
        }
    }

    fn node(&self, state: &State) -> Node {
        if state.cards_dealt < 52 {
            return Node::Chance;
        }
        let Some(contract) = state.contract else {
            let passed_out = state.called == 4 && state.calls().iter().all(|&call| call == PASS);
            let seat = Seat::new((state.dealer() + state.called) % 4);
            return if passed_out {
                Node::Terminal
            } else {
                Node::Decision(seat.into())
            };
        };
        let hand = state.next_hand();
        match state.played {
            52 => Node::Terminal,
            _ if hand == contract.dummy() => Node::Decision(Seat::new(contract.declarer).into()),
            _ => Node::Decision(Seat::new(hand).into()),
        }
    }

    fn plays_from(&self, state: &State, seat: Seat) -> Place {
        if state.contract.is_some() {
            Place::new(state.next_hand())
        } else {
            Place::hand_of(seat)
        }
    }

    fn outcomes(&self, state: &State, mut each: impl FnMut(Action, u32)) {
        let gone = state.dealt.iter().fold(0, |all, hand| all | hand);
        self.list(!gone & ((1 << 52) - 1))
            .for_each(|card| each(Action::card(card), 1));
    }

    fn apply(&self, state: &mut State, by: Actor, action: Action) -> Result<State, Illegal> {
        let before = *state;
        let (index, refused) = (action.index(), Err(Illegal { by, action }));
        match (by, self.node(state)) {
            (Actor::Chance, Node::Chance) => {
                if index >= 52 || state.dealt.iter().any(|hand| hand >> index & 1 == 1) {
                    return refused;
                }
                let seat = state.cards_dealt % 4;
                state.dealt[seat] |= 1 << index;
                state.hand[seat] |= 1 << index;
                state.cards_dealt += 1;
            }
            (Actor::Seat(seat), Node::Decision(seats)) if seats.contains(seat) => match state
                .contract
            {
                None => {
                    if index < PASS || !auction(state.dealer(), state.calls()).allows(index) {
                        return refused;
                    }
                    state.calls[state.called] = index;
                    state.called += 1;
                    let now = auction(state.dealer(), state.calls());
                    if let (true, Some(contract)) = (now.over, now.contract) {
                        state.contract = Some(contract);
                        state.leader = (contract.declarer + 1) % 4;
                    }
                }
                Some(contract) => {
                    let from = state.next_hand();
                    if index >= 52 || following(state.hand[from], state.led()) >> index & 1 == 0 {
                        return refused;
                    }
                    state.play(contract, from, index);
                }
            },
            _ => return refused,
        }
        Ok(before)
    }

    fn undo(&self, state: &mut State, undo: State) {
        *state = undo;
    }

    fn returns(&self, state: &State, out: &mut [i64]) {
        for (seat, out) in out.iter_mut().enumerate() {
            *out = state.tricks[seat % 2] - state.tricks[1 - seat % 2];
        }
    }

    fn view(&self, state: &State, viewer: Viewer, out: &mut ViewWriter<'_>) {
        let count = |set: u64| usize::try_from(set.count_ones()).unwrap();
        let own = |hand: usize| viewer == Viewer::Seat(Seat::new(hand));
        let dummy = state
            .contract
            .filter(|_| state.played > 0)
            .map(Contract::dummy);
        out.carried_in(if self.carried_in_is_silent {
            &[0; 3]
        } else {
            &state.carried
        });
        for (seat, &cards) in state.hand.iter().enumerate() {
            let open = own(seat) || dummy == Some(seat);
            let (shown, hidden) = if open { (cards, 0) } else { (0, count(cards)) };
            out.place(Place::new(seat), self.list(shown), hidden);
        }
        out.place(Place::new(STOCK), [], 52 - state.cards_dealt);
        out.place(
            Place::new(PLAYED),
            state.plays[..state.played]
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
        for (i, &call) in state.calls().iter().enumerate() {
            let head = EventHead {
                decided_by: Some(Seat::new((state.dealer() + i) % 4)),
                action: Some(Action::new(call)),
                ..EventHead::new(CALL)
            };
            out.event(head, [], 0);
        }
        for (i, &(from, card)) in state.plays[..state.played].iter().enumerate() {
            let (from, contract) = (usize::from(from), state.contract.unwrap());
            let player = if from == contract.dummy() {
                contract.declarer
            } else {
                from
            };
            let head = EventHead {
                decided_by: Some(Seat::new(player)),
                from: Some(Place::new(from)),
                to: Some(Place::new(PLAYED)),
                action: Some(Action::new(card.into())),
                ..EventHead::new(PLAY)
            };
            out.event(head, [self.cards[usize::from(card)]], 0);
            if i == 0 && !self.dummy_is_silent {
                let from = Some(Place::new(contract.dummy()));
                let head = EventHead {
                    from,
                    ..EventHead::new(DUMMY_SHOWN)
                };
                out.event(head, self.list(state.dealt[contract.dummy()]), 0);
            }
        }
    }

    fn mask(&self, view: &SeatView, out: &mut Mask) {
        let known = view.knowledge();
        let Viewer::Seat(seat) = known.viewer() else {
            return;
        };
        let actions = |kind| {
            let events = known.events().filter(move |event| event.head.kind == kind);
            events
                .map(|event| event.head.action.unwrap().index())
                .collect::<Vec<_>>()
        };
        let auction = auction(0, &actions(CALL));
        if !auction.over {
            (PASS..ACTIONS)
                .filter(|&call| auction.allows(call))
                .for_each(|call| out.insert(Action::new(call)));
            return;
        }
        let plays = actions(PLAY);
        let led = (plays.len() % 4 > 0).then(|| plays[plays.len() - plays.len() % 4]);
        // On dummy's turn this is dummy's hand and not the viewer's own.
        let place = view.status().plays_from(seat).unwrap();
        let hand = known
            .place(place)
            .shown
            .iter()
            .fold(0, |set, card| set | 1 << card.index());
        bits(following(hand, led)).for_each(|card| out.insert(Action::new(card)));
    }

    fn action_name(&self, by: Actor, action: Action, out: &mut String) {
        let text = match (by, action.index()) {
            (_, card @ 0..52) => self.deck.label(self.cards[card]).name().to_owned(),
            (_, PASS) => "pass".into(),
            (_, DOUBLE) => "double".into(),
            (_, REDOUBLE) => "redouble".into(),
            (_, bid) => format!(
                "{}{}",
                (bid - BID) / 5 + 1,
                ["C", "D", "H", "S", "NT"][(bid - BID) % 5]
            ),
        };
        out.push_str(&text);
    }
}
