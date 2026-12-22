use std::ops::Range;

use cardshark_core::game::{Game, GameNumber};
use cardshark_core::rng::{DecisionDraws, GameCounter, Origin, RootKey};
use cardshark_core::view::{Encoder, SeatView};

use crate::rows::Sizes;
use crate::table::{number, Rules, Table};
use crate::{BatchError, LegalAction, Out, Rows};

/// One seed for many environments: each number in `envs` gets a counter of its
/// own and so its own games.
pub fn one_seed(seed: u64, origin: Origin, envs: Range<u32>) -> Vec<GameCounter> {
    let root = RootKey::from_seed(seed);
    envs.map(|env| GameCounter::new(root, origin, env))
        .collect()
}

/// Many tables at which the same game is played. See the [crate] for its use.
///
/// It gives out what the deciding seats know, and never a state with the cards
/// of the others.
///
/// After [`NoDecision`](BatchError::NoDecision),
/// [`OutOfGames`](BatchError::OutOfGames) or a panic in the middle of a step or a
/// reset, some tables have moved and others have not, and the buffers of a step
/// are partly written. Every later call then gives [`Broken`](BatchError::Broken).
pub struct Batch<G: Game, E> {
    rules: Rules<G, E>,
    tables: Vec<Table<G>>,
    /// Used again for every table, so that a step allocates nothing.
    view: SeatView,
    broken: bool,
}

impl<G: Game, E: Encoder<G>> Batch<G, E> {
    /// One table for each counter, with its first game dealt. Every deal starts
    /// from the same numbers `carried`, see [`Game::start`].
    ///
    /// Two counters with the same seed, origin and environment number play the
    /// same games.
    pub fn new(
        game: G,
        encoder: E,
        counters: Vec<GameCounter>,
        carried: &[i64],
    ) -> Result<Batch<G, E>, BatchError> {
        let sizes = Sizes {
            observation: encoder.shape().iter().product(),
            actions: game.action_count(),
            seats: game.seats(),
        };
        let rules = Rules {
            game,
            encoder,
            carried: carried.to_vec(),
            sizes,
        };
        let mut view = SeatView::new();
        let tables = counters.into_iter().enumerate();
        let tables = tables.map(|(at, games)| rules.table(at, games, &mut view));
        Ok(Batch {
            tables: tables.collect::<Result<_, _>>()?,
            rules,
            view,
            broken: false,
        })
    }

    /// Buffers of the right sizes for this batch, filled with zeros.
    pub fn rows(&self) -> Rows {
        self.rules.sizes.rows(self.tables.len())
    }

    /// The game that is being played at a table.
    ///
    /// # Panics
    /// If there is no such table.
    pub fn number(&self, table: usize) -> GameNumber {
        self.tables[table].number()
    }

    /// The random numbers that the deciding seat of a table may use for this
    /// decision. They say nothing about the cards.
    ///
    /// # Panics
    /// If there is no such table.
    pub fn agent_draws(&self, table: usize) -> Result<DecisionDraws, BatchError> {
        self.unbroken()?;
        Ok(self.tables[table].draws())
    }

    /// Chooses an action for each table, each legal one equally likely: draw 0 of
    /// [`agent_draws`](Batch::agent_draws) below the number of legal actions gives
    /// r, and the action is the r-th legal one, counted from 0. If only one action
    /// is legal, nothing is drawn.
    ///
    /// # Panics
    /// If `actions` does not have one entry for each table.
    pub fn random_actions(&self, actions: &mut [i64]) -> Result<(), BatchError> {
        self.unbroken()?;
        assert_eq!(
            actions.len(),
            self.tables.len(),
            "one action for each table"
        );
        for (action, table) in actions.iter_mut().zip(&self.tables) {
            *action = number(table.random_action().index());
        }
        Ok(())
    }

    /// The key of the information state at a table: what the deciding seat knows
    /// now, in the format of
    /// [`write_key`](cardshark_core::view::Knowledge::write_key).
    ///
    /// # Panics
    /// If there is no such table.
    pub fn info_state_key(&mut self, table: usize) -> Result<Vec<u8>, BatchError> {
        self.unbroken()?;
        let table = &self.tables[table];
        Ok(self.rules.info_state_key(table, &mut self.view))
    }

    /// What the deciding seat of a table may do now, by number.
    ///
    /// # Panics
    /// If there is no such table.
    pub fn legal_actions(&self, table: usize) -> Result<Vec<LegalAction>, BatchError> {
        self.unbroken()?;
        Ok(self.rules.legal_actions(&self.tables[table]))
    }

    /// Writes the rows as they stand now. No table moves; `done` is false and
    /// `returns` is 0 everywhere.
    ///
    /// # Panics
    /// If a buffer has the wrong size.
    pub fn observe(&mut self, out: &mut Out<'_>) -> Result<(), BatchError> {
        self.unbroken()?;
        let sizes = self.rules.sizes;
        sizes.check(self.tables.len(), out);
        for (at, table) in self.tables.iter_mut().enumerate() {
            self.rules
                .observe(table, &mut self.view, sizes.row(out, at));
        }
        Ok(())
    }

    /// Carries out one action at each table and writes the rows. Where a game
    /// ends, `returns` and `finals` tell how, and the next game is dealt at once.
    ///
    /// All actions are checked first. If one is not legal, the error names the
    /// first of them, and nothing has changed.
    ///
    /// # Panics
    /// If a buffer has the wrong size, or there is not one action for each table.
    pub fn step(&mut self, actions: &[i64], out: &mut Out<'_>) -> Result<(), BatchError> {
        self.unbroken()?;
        let sizes = self.rules.sizes;
        assert_eq!(
            actions.len(),
            self.tables.len(),
            "one action for each table"
        );
        sizes.check(self.tables.len(), out);
        for (table, &action) in self.tables.iter().zip(actions) {
            if table.legal(action).is_none() {
                return Err(BatchError::Refused(self.rules.refusal(table, action)));
            }
        }
        // It stays broken if the loop does not reach its end.
        self.broken = true;
        for (at, (table, &action)) in self.tables.iter_mut().zip(actions).enumerate() {
            let action = table.legal(action).expect("checked above");
            self.rules
                .step(table, &mut self.view, action, sizes.row(out, at))?;
        }
        self.broken = false;
        Ok(())
    }

    /// Gives up the game at one table and deals the next one. With a counter, the
    /// table goes on with the games of that counter. Call
    /// [`observe`](Batch::observe) to see the new row.
    ///
    /// # Panics
    /// If there is no such table.
    pub fn reset(&mut self, table: usize, games: Option<GameCounter>) -> Result<(), BatchError> {
        self.unbroken()?;
        let (at, table) = (table, &mut self.tables[table]);
        self.broken = true;
        match games {
            Some(games) => *table = self.rules.table(at, games, &mut self.view)?,
            None => self.rules.next_game(table, &mut self.view)?,
        }
        self.broken = false;
        Ok(())
    }

    /// The actions of the game that is being played at a table, one after the
    /// other, as [`step`](Batch::step) took them. With the [`number`](Batch::number)
    /// of the game they rebuild the table, see [`replay`](Batch::replay).
    ///
    /// **For training only.** With the seed they give away every hand, and some
    /// are secret themselves, such as the cards that a seat passes. So they are
    /// for the checkpoint of a run and for no player, learner, log or model, and
    /// those of a [`Lobby`](BatchError::Lobby) game are refused.
    ///
    /// # Panics
    /// If there is no such table.
    pub fn unfinished(&self, table: usize) -> Result<Vec<i64>, BatchError> {
        self.unbroken()?;
        let table = &self.tables[table];
        if table.origin() == Origin::Lobby {
            return Err(BatchError::Lobby);
        }
        let made = table.made().iter();
        Ok(made.map(|action| number(action.index())).collect())
    }

    /// Carries out actions at one table and writes no rows. Right after a deal,
    /// what [`unfinished`](Batch::unfinished) gave brings the table back to where
    /// it was, with the same random numbers for everything that follows.
    ///
    /// If one of them is not legal or ends the game, the batch is
    /// [`Broken`](BatchError::Broken) afterwards.
    ///
    /// # Panics
    /// If there is no such table.
    pub fn replay(&mut self, table: usize, actions: &[i64]) -> Result<(), BatchError> {
        self.unbroken()?;
        self.broken = true;
        let table = &mut self.tables[table];
        self.rules.replay(table, &mut self.view, actions)?;
        self.broken = false;
        Ok(())
    }

    fn unbroken(&self) -> Result<(), BatchError> {
        if self.broken {
            return Err(BatchError::Broken);
        }
        Ok(())
    }
}
