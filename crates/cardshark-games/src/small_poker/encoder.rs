use cardshark_core::game::{Action, Game, Place};
use cardshark_core::view::{CardsSeen, Encoder, EventKind, Field, Knowledge, Viewer};

use super::betting::Move;
use super::rules::{SmallPoker, MOVE};

/// What a seat of Kuhn or Leduc poker knows, as numbers from 0 to 1. Layout
/// version 1; it has 62 numbers for Leduc, 25 for Kuhn and 43 for Kuhn with
/// three players.
///
/// | Field | Leduc | Kuhn | Kuhn for 3 | Content |
/// |---|---|---|---|---|
/// | position | 2 | 2 | 3 | 1 at the number of the own seat; seat 0 begins each round |
/// | own card | 6 | 3 | 4 | 1 at the card, in the order of the deck |
/// | other card | 6 | 3 | 2, 4 | the same for each other seat, once it has shown its card |
/// | chips paid | 2 | 2 | 3 | own, then others; as a share of the most that a seat can pay |
/// | moves | 2, 4, 5 | 1, 3, 5 | 1, 5, 5 | round, number of the move in the round, action |
/// | open card | 6 | none | none | 1 at the card, once it is open |
///
/// Whatever is not known or has not happened is 0. The other seats follow in
/// the order in which they act after the own one. In a round, the seats move in
/// turn, beginning with seat 0.
///
/// A spectator has no position. In its view, "own" stands for seat 0 and
/// the others for the seats after it.
#[derive(Clone, Debug)]
pub struct SmallPokerEncoder {
    fields: Vec<Field>,
    shape: [usize; 1],
    moves_in_a_round: usize,
}

impl SmallPokerEncoder {
    pub fn new(game: &SmallPoker) -> SmallPokerEncoder {
        let (seats, cards) = (game.seats(), game.deck().type_count());
        let others = [seats - 1, cards];
        // With one other seat, there is nothing to count.
        let others = if seats == 2 { &others[1..] } else { &others };
        let cards = [cards];
        let rounds = &game.stakes().rounds;
        let moves = rounds.iter().map(|round| round.most_moves(seats));
        let moves_in_a_round = moves.max().expect("a game has a round");
        let moves = [rounds.len(), moves_in_a_round, Move::ALL.len()];
        let mut fields = vec![
            Field::new("position", "1 at the number of the own seat", &[seats]),
            Field::new("own card", "1 at the type of the card", &cards),
            Field::new(
                "other card",
                "the same for each other seat, in turn, once it is shown",
                others,
            ),
            Field::new(
                "chips paid",
                "own, then others in turn, as a share of the most that a seat can pay",
                &[seats],
            ),
            Field::new("moves", "round, move in the round, action", &moves),
        ];
        if rounds.len() > 1 {
            fields.push(Field::new("open card", "1 at the type of the card", &cards));
        }
        SmallPokerEncoder {
            shape: [fields.iter().map(Field::size).sum()],
            fields,
            moves_in_a_round,
        }
    }
}

impl Encoder<SmallPoker> for SmallPokerEncoder {
    fn version(&self) -> u32 {
        1
    }

    fn shape(&self) -> &[usize] {
        &self.shape
    }

    fn fields(&self) -> &[Field] {
        &self.fields
    }

    fn encode(&self, game: &SmallPoker, known: &Knowledge, out: &mut [f32]) {
        out.fill(0.0);
        let mut fields = Field::split(&self.fields, out);
        let mut next = || fields.next().expect("the game of this encoder");
        let show = |cards: CardsSeen<'_>, field: &mut [f32]| {
            cards
                .shown
                .iter()
                .for_each(|card| field[card.index()] = 1.0);
        };

        let position = next();
        let own = match known.viewer() {
            Viewer::Seat(seat) => {
                position[seat.index()] = 1.0;
                seat.index()
            }
            Viewer::Public => 0,
        };
        show(known.place(Place::new(own)), next());
        let others = next().chunks_exact_mut(game.deck().type_count());
        let seats = (own..game.seats()).chain(0..own);
        for (card, seat) in others.zip(seats.clone().skip(1)) {
            show(known.place(Place::new(seat)), card);
        }
        let most = chips(game.stakes().most_paid());
        for (number, seat) in next().iter_mut().zip(seats) {
            *number = chips(known.facts()[seat]) / most;
        }

        let moves = next();
        let (mut round, mut made) = (0, 0);
        for event in known.events() {
            let head = event.head;
            if head.kind == MOVE {
                let action = head.action.map(Action::index);
                let at = (round * self.moves_in_a_round + made) * Move::ALL.len();
                moves[at + action.expect("every move is public")] = 1.0;
                made += 1;
            } else if head.kind == EventKind::Dealt && head.to == Some(game.board()) {
                (round, made) = (round + 1, 0);
            }
        }
        if round > 0 {
            show(known.place(game.board()), next());
        }
    }
}

/// Exact, because a seat pays few chips.
fn chips(number: i64) -> f32 {
    f32::from(i16::try_from(number).expect("few chips"))
}
