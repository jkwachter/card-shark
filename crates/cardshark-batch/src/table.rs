use cardshark_core::game::{
    draw_outcome, legal_actions, Action, Actor, Game, GameNumber, Mask, Node, Seat,
};
use cardshark_core::rng::{
    DecisionDraws, GameAddress, GameCounter, Origin, ShuffleDraws, ShuffleKey,
};
use cardshark_core::view::{Encoder, SeatView, Viewer};

use crate::rows::{Row, Sizes};
use crate::{BatchError, Refusal};

/// An action that the deciding seat may take now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LegalAction {
    /// What [`step`](crate::Batch::step) takes.
    pub number: i64,
    /// The word for it. Programs may rely on it, so it is not a text for a screen.
    pub name: String,
}

/// What all tables share. Nothing here ever changes, so several threads may use
/// it at once.
pub(crate) struct Rules<G, E> {
    pub game: G,
    pub encoder: E,
    pub carried: Vec<i64>,
    pub sizes: Sizes,
}

/// One table. Between two calls it waits for `seat`, and `mask` holds what that
/// seat may do.
///
/// Nothing here depends on another table, so it will not matter which thread
/// moves a table, or when.
pub(crate) struct Table<G: Game> {
    /// Its place in the batch, for messages.
    at: usize,
    games: GameCounter,
    address: GameAddress,
    key: ShuffleKey,
    dealer: ShuffleDraws,
    state: G::State,
    /// How many actions each seat has decided in this deal.
    decided: Vec<u32>,
    /// What the seats have chosen in this deal, one after the other. With the
    /// address it says all that has happened, so it is as secret as the state.
    made: Vec<Action>,
    seat: Seat,
    mask: Mask,
}

impl<G: Game> Table<G> {
    pub fn number(&self) -> GameNumber {
        GameNumber {
            env: self.address.env(),
            game: self.address.game(),
            shuffle: 0,
        }
    }

    pub fn origin(&self) -> Origin {
        self.address.origin()
    }

    pub fn made(&self) -> &[Action] {
        &self.made
    }

    /// The numbers for the decision that the table waits for.
    pub fn draws(&self) -> DecisionDraws {
        let seat = self.seat.index();
        let number = u32::try_from(seat).expect("a seat is a small number");
        self.key.agent(number, self.decided[seat])
    }

    pub fn random_action(&self) -> Action {
        let chosen = match self.mask.count() {
            1 => 0,
            legal => {
                let legal = u64::try_from(legal).expect("there are few actions");
                usize::try_from(self.draws().below(legal)).expect("there are few actions")
            }
        };
        self.mask.iter().nth(chosen).expect("a legal action")
    }

    /// The action with this number, if it is legal now.
    pub fn legal(&self, number: i64) -> Option<Action> {
        let action = self.action(number)?;
        self.mask.contains(action).then_some(action)
    }

    /// The action with this number, if the game has one.
    fn action(&self, number: i64) -> Option<Action> {
        let index = usize::try_from(number).ok()?;
        (index < self.mask.len()).then(|| Action::new(index))
    }
}

impl<G: Game, E: Encoder<G>> Rules<G, E> {
    /// A table with the first game of this counter. `view` is then that of the
    /// seat that decides.
    pub fn table(
        &self,
        at: usize,
        mut games: GameCounter,
        view: &mut SeatView,
    ) -> Result<Table<G>, BatchError> {
        let address = games.next_game()?;
        let key = address.shuffle(0);
        let mut table = Table {
            at,
            games,
            address,
            key,
            dealer: key.draws(),
            state: self.game.start(&self.carried)?,
            decided: vec![0; self.sizes.seats],
            made: Vec::new(),
            seat: Seat::new(0),
            mask: Mask::new(),
        };
        self.reach_first_decision(&mut table, view)?;
        Ok(table)
    }

    /// Deals the next game of the table. `view` is then that of the seat that
    /// decides.
    pub fn next_game(&self, table: &mut Table<G>, view: &mut SeatView) -> Result<(), BatchError> {
        table.address = table.games.next_game()?;
        table.key = table.address.shuffle(0);
        table.dealer = table.key.draws();
        table.state = self.game.start(&self.carried)?;
        table.decided.fill(0);
        table.made.clear();
        self.reach_first_decision(table, view)
    }

    fn reach_first_decision(
        &self,
        table: &mut Table<G>,
        view: &mut SeatView,
    ) -> Result<(), BatchError> {
        if self.go_on(table, view) {
            return Ok(());
        }
        Err(BatchError::NoDecision {
            table: table.at,
            number: table.number(),
        })
    }

    /// Lets chance act until a seat has to decide, and asks that seat. Returns
    /// false if the deal is over instead.
    fn go_on(&self, table: &mut Table<G>, view: &mut SeatView) -> bool {
        loop {
            match self.game.node(&table.state) {
                Node::Chance => {
                    let outcome = draw_outcome(&self.game, &table.state, |n| table.dealer.below(n));
                    let done = self.game.apply(&mut table.state, Actor::Chance, outcome);
                    done.expect("the game accepts the outcomes that it lists");
                }
                Node::Decision(seats) => {
                    // The same order as in `play`. The other seats cannot see it.
                    table.seat = seats.iter().next().expect("somebody decides");
                    self.ask(table, view);
                    return true;
                }
                Node::Terminal => return false,
            }
        }
    }

    fn ask(&self, table: &mut Table<G>, view: &mut SeatView) {
        view.fill(&self.game, &table.state, Viewer::Seat(table.seat));
        legal_actions(&self.game, view, &mut table.mask);
    }

    /// Writes who decides, what that seat may do, and what it knows.
    fn show(&self, table: &Table<G>, view: &SeatView, row: Row<'_>) {
        *row.seat = number(table.seat.index());
        row.mask.fill(false);
        for action in table.mask.iter() {
            row.mask[action.index()] = true;
        }
        self.encoder
            .encode(&self.game, view.knowledge(), row.observation);
    }

    /// Writes the row of a table that does not move.
    pub fn observe(&self, table: &mut Table<G>, view: &mut SeatView, row: Row<'_>) {
        *row.done = false;
        row.returns.fill(0);
        self.ask(table, view);
        self.show(table, view, row);
    }

    /// Carries out a legal action, and lets chance act until a seat has to decide.
    /// Returns false if the deal is over instead.
    fn decide(&self, table: &mut Table<G>, view: &mut SeatView, action: Action) -> bool {
        let by = Actor::Seat(table.seat);
        let done = self.game.apply(&mut table.state, by, action);
        done.expect("the game accepts what its mask allows");
        table.decided[table.seat.index()] += 1;
        table.made.push(action);
        self.go_on(table, view)
    }

    /// Carries out the actions of a game that was not finished. Each of them must
    /// be legal in its turn, and the game must still run after the last one.
    pub fn replay(
        &self,
        table: &mut Table<G>,
        view: &mut SeatView,
        actions: &[i64],
    ) -> Result<(), BatchError> {
        for (turn, &action) in actions.iter().enumerate() {
            let legal = table.legal(action);
            if !legal.is_some_and(|action| self.decide(table, view, action)) {
                return Err(BatchError::Replay {
                    table: table.at,
                    number: table.number(),
                    turn,
                });
            }
        }
        Ok(())
    }

    /// Carries out a legal action and writes the row. If that ends the game, the
    /// row tells how, and the next game is dealt.
    pub fn step(
        &self,
        table: &mut Table<G>,
        view: &mut SeatView,
        action: Action,
        mut row: Row<'_>,
    ) -> Result<(), BatchError> {
        *row.done = !self.decide(table, view, action);
        if *row.done {
            self.game.returns(&table.state, row.returns);
            if let Some(finals) = row.finals.as_deref_mut() {
                for seat in 0..self.sizes.seats {
                    view.fill(&self.game, &table.state, Viewer::Seat(Seat::new(seat)));
                    let part = &mut finals[seat * self.sizes.observation..];
                    let part = &mut part[..self.sizes.observation];
                    self.encoder.encode(&self.game, view.knowledge(), part);
                }
            }
            self.next_game(table, view)?;
        } else {
            row.returns.fill(0);
        }
        self.show(table, view, row);
        Ok(())
    }

    pub fn refusal(&self, table: &Table<G>, number: i64) -> Refusal {
        let name = table.action(number).map(|action| self.name(table, action));
        Refusal {
            table: table.at,
            seat: table.seat,
            action: number,
            name,
            legal: self.legal_actions(table),
        }
    }

    /// What the deciding seat may do, by number.
    pub fn legal_actions(&self, table: &Table<G>) -> Vec<LegalAction> {
        let legal = table.mask.iter().map(|action| LegalAction {
            number: number(action.index()),
            name: self.name(table, action),
        });
        legal.collect()
    }

    fn name(&self, table: &Table<G>, action: Action) -> String {
        let mut name = String::new();
        let by = Actor::Seat(table.seat);
        self.game.action_name(by, action, &mut name);
        name
    }

    /// The key of what the deciding seat knows.
    pub fn info_state_key(&self, table: &Table<G>, view: &mut SeatView) -> Vec<u8> {
        view.fill(&self.game, &table.state, Viewer::Seat(table.seat));
        view.knowledge().key()
    }
}

/// A seat or an action, as the caller gets it.
pub(crate) fn number(index: usize) -> i64 {
    i64::try_from(index).expect("there are few seats and actions")
}
