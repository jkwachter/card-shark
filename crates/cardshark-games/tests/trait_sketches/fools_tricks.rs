//! Fool's Tricks, a game made for tests and played with the invented deck. It
//! needs everything that habits of the French deck get wrong.
//!
//! 1. Three players. Chance deals four cards to each, one at a time around the
//!    table, and turns one more card face up.
//! 2. The suit of that card is trump. If it is a fool, there is no trump.
//! 3. All players choose two cards at the same time and pass them to the left,
//!    which is the next seat.
//! 4. Seat 0 leads to the first trick, the winner of a trick to the next one.
//! 5. The first card with a suit decides which suit the others must follow.
//!    Whoever cannot may play any card. A fool may always be played.
//! 6. The highest trump wins, otherwise the highest card of the suit that was
//!    decided. The ranks rise from one to crown. Of two equal cards the later
//!    one wins. A fool never wins, unless all three are fools; then the first
//!    one does.
//! 7. A seat gets 3 for each trick and pays 4 for the deal.
//!
//! On request, the game contains one mistake.

use cardshark_core::cards::{Attribute, CardType, Deck, Value};
use cardshark_core::game::*;
use cardshark_core::view::{Event, EventHead, EventKind, Knowledge, SeatView, ViewWriter, Viewer};

use crate::decks::invented::invented_deck;

const SEATS: usize = 3;
const HAND: usize = 4;
const PASSED: usize = 2;
const STOCK: usize = 3;
const TURNED: usize = 4;
const PLAYED: usize = 5;
pub const PASS: EventKind = EventKind::Named(0);
pub const PLAY: EventKind = EventKind::Named(1);

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Mistake {
    // Habits of the French deck.
    /// Computes one of four suits from the number of a card.
    FourSuits,
    /// Takes "no suit" for a suit that must be followed.
    NoSuitIsASuit,
    /// Keeps hands as sets, so the second of two equal cards is lost.
    HandsAreSets,
    FirstOfEqualCardsWins,

    // Slips that can happen in any game.
    /// Tells the view that the cards of a hand came one after the other.
    WaveForEachCard,
    /// Names the first card that was dealt as the action of an event.
    FirstCardInAction,
    /// Shows only one of two equal cards to their owner.
    HandShownAsSet,
    StockNeverShrinks,
    StartsFromAnything,
    MaskTooWide,
    MaskTooNarrow,
    RefusalChangesState,
    UndoForgetsPlay,
    /// Shows dealt cards in their place, but does not report that they came.
    DealNotReported,
    /// Shows a played card in its place, but reports it as hidden.
    PlayReportedHidden,
    SeatSeesOtherHand,
    SpectatorSeesHands,
    /// Gives each kind of card the same chance, however many are left.
    WeightOfOne,
    ReturnsAddUp,
    OrderShownToSpectator,
    /// The turned card is reported, but seat 1 sees only its back on the table.
    TurnedCardFaceDown,
    /// Seat 1 is told of one card too many that was dealt to seat 0.
    OneCardTooMany,
    /// The rules also accept this, whenever it is refused.
    Accepts(Actor, usize),
    /// The rules accept moves after the last one.
    PlaysOn,
    /// The error for another seat names seat 0. Whoever asks is then told what
    /// seat 0 may play.
    RefusalNamesSeat0,
    PlacesSwapped,
    // Each leaves a list of the view shorter or longer than its names.
    /// Leaves the played cards out as long as there are none.
    PlaceLeftOut,
    FactLeftOut,
    /// Shows a carried-in number, but nothing is carried in.
    NumberTooMany,
    /// No mistake: deals nothing to seat 0, which must not show.
    DealsNothing,
    /// Stops in the middle of showing the cards of seat 0.
    PanicsInView,
}

pub struct FoolsTricks {
    deck: Deck,
    suit: Attribute,
    rank: Attribute,
    names: Names,
    mistake: Option<Mistake>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct State {
    /// In the order in which they were dealt, as games will often keep them. It
    /// must not show. The last one is the card turned up.
    deal: [Option<CardType>; SEATS * HAND + 1],
    hands: [[Option<CardType>; HAND]; SEATS],
    /// What each seat passes, also while it is still choosing.
    passes: [[Option<CardType>; PASSED]; SEATS],
    plays: [Option<(Seat, CardType)>; SEATS * HAND],
    leader: Seat,
    tricks: [i64; SEATS],
}

fn all<T: Copy>(slots: &[Option<T>]) -> Vec<T> {
    slots.iter().flatten().copied().collect()
}

fn put<T>(slots: &mut [Option<T>], item: T) {
    *slots.iter_mut().find(|slot| slot.is_none()).unwrap() = Some(item);
}

fn take(hand: &mut [Option<CardType>], card: CardType) {
    *hand.iter_mut().find(|slot| **slot == Some(card)).unwrap() = None;
}

fn count(cards: &[CardType], card: CardType) -> usize {
    cards.iter().filter(|&&other| other == card).count()
}

fn left_of(seat: usize) -> usize {
    (seat + 1) % SEATS
}

impl State {
    fn passing(&self) -> bool {
        self.passes.as_flattened().contains(&None)
    }

    fn pass_on(&mut self) {
        for (hand, cards) in self.hands.iter_mut().zip(&self.passes) {
            all(cards).into_iter().for_each(|card| take(hand, card));
        }
        for (giver, cards) in self.passes.iter().enumerate() {
            let hand = &mut self.hands[left_of(giver)];
            all(cards).into_iter().for_each(|card| put(hand, card));
        }
    }
}

impl FoolsTricks {
    pub fn new(mistake: Option<Mistake>) -> FoolsTricks {
        let deck = invented_deck();
        let text = |words: &[&str]| words.iter().map(|&word| word.to_owned()).collect();
        FoolsTricks {
            suit: deck.attribute_named("suit").unwrap(),
            rank: deck.attribute_named("rank").unwrap(),
            deck,
            names: Names {
                places: text(&["hand 0", "hand 1", "hand 2", "stock", "turned up", "played"]),
                events: text(&["pass", "play"]),
                facts: text(&["tricks 0", "tricks 1", "tricks 2"]),
                carried_in: vec![],
            },
            mistake,
        }
    }

    fn has(&self, mistake: Mistake) -> bool {
        self.mistake == Some(mistake)
    }

    fn suit(&self, card: CardType) -> Option<usize> {
        let suit = self.deck.value(card, self.suit).map(Value::index);
        if self.has(Mistake::FourSuits) {
            return suit.map(|_| (card.index() - 1) % 4);
        }
        suit
    }

    /// Rule 3: each copy that is not picked yet.
    fn passable(&self, hand: &[CardType], picks: &[CardType]) -> Vec<CardType> {
        let left = |&card: &CardType| count(hand, card) > count(picks, card);
        hand.iter().copied().filter(left).collect()
    }

    /// Rule 5. `trick` holds the cards already in the present trick.
    fn playable(&self, hand: &[CardType], trick: &[CardType]) -> Vec<CardType> {
        let strict = self.has(Mistake::NoSuitIsASuit);
        let mut suits = trick.iter().map(|&card| self.suit(card));
        let Some(led) = suits.find(|suit| suit.is_some() || strict) else {
            return hand.to_vec();
        };
        let follows = |card: CardType| self.suit(card) == led;
        let void = !hand.iter().any(|&card| follows(card));
        let free = |card: CardType| self.suit(card).is_none() && !strict;
        let legal = |&card: &CardType| void || follows(card) || free(card);
        hand.iter().copied().filter(legal).collect()
    }

    /// Rule 6.
    fn winner(&self, trick: &[(Seat, CardType)], turned: CardType) -> Seat {
        let trump = self.suit(turned);
        let led = trick.iter().find_map(|play| self.suit(play.1));
        // None for a card that cannot win.
        let strength = |card: CardType| {
            let suit = self.suit(card)?;
            let counts = Some(suit) == trump || Some(suit) == led;
            counts.then(|| (Some(suit) == trump, self.deck.value(card, self.rank)))
        };
        let mut best = trick[0];
        for &play in &trick[1..] {
            let (new, old) = (strength(play.1), strength(best.1));
            let equal_wins = new.is_some() && !self.has(Mistake::FirstOfEqualCardsWins);
            if new > old || new == old && equal_wins {
                best = play;
            }
        }
        best.0
    }
}

impl Game for FoolsTricks {
    type State = State;
    type Undo = State;

    fn deck(&self) -> &Deck {
        &self.deck
    }
    fn seats(&self) -> usize {
        SEATS
    }
    fn action_count(&self) -> usize {
        self.deck.type_count()
    }
    fn names(&self) -> &Names {
        &self.names
    }

    fn start(&self, carried: &[i64]) -> Result<State, CarriedInError> {
        if !carried.is_empty() && !self.has(Mistake::StartsFromAnything) {
            return Err(CarriedInError("nothing is carried into a deal".into()));
        }
        Ok(State {
            deal: [None; SEATS * HAND + 1],
            hands: [[None; HAND]; SEATS],
            passes: [[None; PASSED]; SEATS],
            plays: [None; SEATS * HAND],
            leader: Seat::new(0),
            tricks: [0; SEATS],
        })
    }

    fn node(&self, state: &State) -> Node {
        if state.deal.contains(&None) {
            Node::Chance
        } else if state.passing() {
            let owes = |&seat: &usize| state.passes[seat].contains(&None);
            Node::Decision((0..SEATS).filter(owes).map(Seat::new).collect())
        } else if state.plays.contains(&None) {
            let turn = state.leader.index() + all(&state.plays).len();
            Node::Decision(Seat::new(turn % SEATS).into())
        } else {
            Node::Terminal
        }
    }

    fn outcomes(&self, state: &State, mut each: impl FnMut(Action, u32)) {
        let dealt = all(&state.deal);
        for card in self.deck.card_types() {
            let mut left = self.deck.copies(card) - count(&dealt, card);
            if self.has(Mistake::WeightOfOne) {
                left = left.min(1);
            }
            if left > 0 {
                each(Action::card(card), u32::try_from(left).unwrap());
            }
        }
    }

    fn apply(&self, state: &mut State, by: Actor, action: Action) -> Result<State, Illegal> {
        let before = *state;
        let named = match by {
            Actor::Seat(_) if self.has(Mistake::RefusalNamesSeat0) => Actor::Seat(Seat::new(0)),
            _ => by,
        };
        let mut refused = Err(Illegal { by: named, action });
        if self.has(Mistake::Accepts(by, action.index()))
            || self.has(Mistake::PlaysOn) && self.node(state) == Node::Terminal
        {
            refused = Ok(before);
        }
        let Some(card) = self.deck.card_type(action.index()) else {
            return refused;
        };
        match (by, self.node(state)) {
            (Actor::Chance, Node::Chance) => {
                let dealt = all(&state.deal);
                if count(&dealt, card) == self.deck.copies(card) {
                    return refused;
                }
                put(&mut state.deal, card);
                if dealt.len() < SEATS * HAND {
                    let hand = &mut state.hands[dealt.len() % SEATS];
                    if !(self.has(Mistake::HandsAreSets) && hand.contains(&Some(card))) {
                        put(hand, card);
                    }
                }
            }
            (Actor::Seat(seat), Node::Decision(seats)) if seats.contains(seat) => {
                let hand = all(&state.hands[seat.index()]);
                let passing = state.passing();
                let legal = if passing {
                    self.passable(&hand, &all(&state.passes[seat.index()]))
                } else {
                    let plays = all(&state.plays);
                    let cards: Vec<_> = plays.iter().map(|play| play.1).collect();
                    self.playable(&hand, &cards[cards.len() / SEATS * SEATS..])
                };
                if !legal.contains(&card) {
                    if self.has(Mistake::RefusalChangesState) {
                        state.tricks[0] += 1;
                    }
                    return refused;
                }
                if passing {
                    put(&mut state.passes[seat.index()], card);
                    if !state.passing() {
                        state.pass_on();
                    }
                } else {
                    take(&mut state.hands[seat.index()], card);
                    put(&mut state.plays, (seat, card));
                    let plays = all(&state.plays);
                    if plays.len().is_multiple_of(SEATS) {
                        let turned = state.deal[SEATS * HAND].unwrap();
                        state.leader = self.winner(&plays[plays.len() - SEATS..], turned);
                        state.tricks[state.leader.index()] += 1;
                    }
                }
            }
            _ => return refused,
        }
        Ok(before)
    }

    fn undo(&self, state: &mut State, undo: State) {
        let plays = state.plays;
        *state = undo;
        if self.has(Mistake::UndoForgetsPlay) {
            state.plays = plays;
        }
    }

    fn returns(&self, state: &State, out: &mut [i64]) {
        for (out, tricks) in out.iter_mut().zip(state.tricks) {
            if !self.has(Mistake::ReturnsAddUp) {
                *out = 0;
            }
            *out += 3 * tricks - 4;
        }
    }

    fn view(&self, state: &State, viewer: Viewer, out: &mut ViewWriter<'_>) {
        let own = |seat: usize| {
            viewer == Viewer::Seat(Seat::new(seat))
                || self.has(Mistake::SeatSeesOtherHand) && viewer == Viewer::Seat(Seat::new(0))
                || self.has(Mistake::SpectatorSeesHands) && viewer == Viewer::Public
        };
        let look = |open: bool, cards: Vec<CardType>| match open {
            true => (cards, 0),
            false => (vec![], cards.len()),
        };
        let carried: &[i64] = if self.has(Mistake::NumberTooMany) {
            &[0]
        } else {
            &[]
        };
        out.carried_in(carried);
        let seat_1 = viewer == Viewer::Seat(Seat::new(1));
        for (seat, hand) in state.hands.iter().enumerate() {
            let (mut shown, hidden) = look(own(seat), all(hand));
            if self.has(Mistake::HandShownAsSet) {
                shown.sort_unstable();
                shown.dedup();
            }
            let swapped = self.has(Mistake::PlacesSwapped) && seat < 2;
            let place = if swapped { 1 - seat } else { seat };
            out.place(Place::new(place), shown, hidden);
        }
        let dealt = all(&state.deal);
        let stuck = self.has(Mistake::StockNeverShrinks);
        let gone = if stuck { 0 } else { dealt.len() };
        out.place(Place::new(STOCK), [], self.deck.card_count() - gone);
        let turned = state.deal[SEATS * HAND];
        if seat_1 && self.has(Mistake::TurnedCardFaceDown) {
            out.place(Place::new(TURNED), None, usize::from(turned.is_some()));
        } else {
            out.place(Place::new(TURNED), turned, 0);
        }
        let plays = all(&state.plays);
        if !(plays.is_empty() && self.has(Mistake::PlaceLeftOut)) {
            out.place(Place::new(PLAYED), plays.iter().map(|play| play.1), 0);
        }

        // One call for each card, as a game that deals card by card will do it.
        let silent = self.has(Mistake::DealNotReported);
        for (i, &card) in dealt.iter().enumerate().filter(|_| !silent) {
            let turned = i == SEATS * HAND;
            let place = if turned { TURNED } else { i % SEATS };
            let (shown, mut hidden) = look(turned || own(place), vec![card]);
            hidden += usize::from(seat_1 && i == 0 && self.has(Mistake::OneCardTooMany));
            out.dealt(Place::new(place), shown, hidden);
            if self.has(Mistake::WaveForEachCard) {
                out.next_wave();
            }
        }
        assert!(!self.has(Mistake::PanicsInView), "planted");
        if !state.passing() {
            for (giver, cards) in state.passes.iter().enumerate() {
                let to = left_of(giver);
                let (shown, hidden) = look(own(giver) || own(to), all(cards));
                let head = EventHead {
                    decided_by: Some(Seat::new(giver)),
                    from: Some(Place::new(giver)),
                    to: Some(Place::new(to)),
                    ..EventHead::new(PASS)
                };
                out.event(head, shown, hidden);
            }
        }
        for (seat, card) in plays {
            if self.has(Mistake::PlayReportedHidden) {
                out.event(EventHead::new(PLAY), [], 1);
                continue;
            }
            let head = EventHead {
                decided_by: Some(seat),
                from: Some(Place::hand_of(seat)),
                to: Some(Place::new(PLAYED)),
                action: Some(Action::card(card)),
                ..EventHead::new(PLAY)
            };
            out.event(head, [card], 0);
        }
        if self.has(Mistake::DealsNothing) {
            out.dealt(Place::new(0), None, 0);
        }
        let spectator = viewer == Viewer::Public && self.has(Mistake::OrderShownToSpectator);
        if spectator || self.has(Mistake::FirstCardInAction) {
            let action = dealt.first().copied().map(Action::card);
            let head = EventHead::new(PLAY);
            out.event(EventHead { action, ..head }, [], 0);
        }
        if let (Viewer::Seat(seat), Node::Decision(_), true) =
            (viewer, self.node(state), state.passing())
        {
            let picks = all(&state.passes[seat.index()]);
            match PASSED - picks.len() {
                0 => out.committed(picks),
                to_choose => out.picks(picks, to_choose),
            }
        }
    }

    fn facts(&self, known: &Knowledge, out: &mut Vec<i64>) {
        let plays = known.events().filter(|event| event.head.kind == PLAY);
        let play = |event: Event<'_>| Some((event.head.decided_by?, *event.cards.shown.first()?));
        let plays: Vec<_> = plays.filter_map(play).collect();
        let mut tricks = [0; SEATS];
        for trick in plays.as_chunks::<SEATS>().0 {
            let Some(&turned) = known.place(Place::new(TURNED)).shown.first() else {
                break;
            };
            tricks[self.winner(trick, turned).index()] += 1;
        }
        let left_out = usize::from(self.has(Mistake::FactLeftOut));
        out.extend(&tricks[left_out..]);
    }

    fn mask(&self, view: &SeatView, out: &mut Mask) {
        let known = view.knowledge();
        let Viewer::Seat(seat) = known.viewer() else {
            return;
        };
        let hand = known.place(Place::hand_of(seat)).shown;
        let mut legal = if known.events().any(|event| event.head.kind == PASS) {
            let plays = known.events().filter(|event| event.head.kind == PLAY);
            let cards: Vec<_> = plays.flat_map(|event| event.cards.shown).copied().collect();
            self.playable(hand, &cards[cards.len() / SEATS * SEATS..])
        } else {
            self.passable(hand, known.picks())
        };
        if self.has(Mistake::MaskTooWide) {
            legal = self.deck.card_types().collect();
        }
        if self.has(Mistake::MaskTooNarrow) && legal.len() > 1 {
            legal.pop();
        }
        legal
            .into_iter()
            .for_each(|card| out.insert(Action::card(card)));
    }

    fn action_name(&self, _by: Actor, action: Action, out: &mut String) {
        let card = self.deck.card_type(action.index()).unwrap();
        out.push_str(self.deck.label(card).name());
    }
}
