use cardshark_core::game::{Action, Game, Place};
use cardshark_core::view::{CardsSeen, Encoder, EventKind, Field, Knowledge, Viewer};

use super::betting::Move;
use super::rules::{SmallPoker, MOVE};

/// What a seat of Kuhn or Leduc poker knows, as numbers from 0 to 1. Layout
/// version 1; for Leduc it has 62 numbers, for Kuhn 25.
///
/// | Field | Leduc | Kuhn | Content |
/// |---|---|---|---|
/// | position | 2 | 2 | 1 at the number of the own seat; seat 0 begins each round |
/// | own card | 6 | 3 | 1 at the card, in the order of the deck |
/// | other card | 6 | 3 | the same, once the other seat has shown it |
/// | chips paid | 2 | 2 | own, other; as a share of the most that a seat can pay |
/// | moves | 2, 4, 5 | 1, 3, 5 | round, number of the move in the round, action |
/// | open card | 6 | none | 1 at the card, once it is open |
///
/// Whatever is not known or has not happened is 0. The moves of a round change
/// seats, beginning with seat 0.
///
/// A spectator has no position. In its view, "own" stands for seat 0 and "other"
/// for seat 1.
#[derive(Clone, Debug)]
pub struct SmallPokerEncoder {
    fields: Vec<Field>,
    shape: [usize; 1],
    moves_in_a_round: usize,
}

impl SmallPokerEncoder {
    pub fn new(game: &SmallPoker) -> SmallPokerEncoder {
        let cards = [game.deck().type_count()];
        let rounds = &game.stakes().rounds;
        let moves = rounds.iter().map(|round| round.most_moves(game.seats()));
        let moves_in_a_round = moves.max().expect("a game has a round");
        let moves = [rounds.len(), moves_in_a_round, Move::ALL.len()];
        let mut fields = vec![
            Field::new("position", "1 at the number of the own seat", &[2]),
            Field::new("own card", "1 at the type of the card", &cards),
            Field::new("other card", "the same, once it is shown", &cards),
            Field::new(
                "chips paid",
                "own and other, as a share of the most that a seat can pay",
                &[2],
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
        assert!(
            game.seats() == 2,
            "observations exist for two players only, so far"
        );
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
        let seats = [own, 1 - own];
        for seat in seats {
            show(known.place(Place::new(seat)), next());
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
