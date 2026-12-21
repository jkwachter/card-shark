/// Where a [`Batch`](crate::Batch) writes, one row for each table. It borrows the
/// buffers for one call and keeps nothing of them.
///
/// [`Batch::rows`](crate::Batch::rows) makes buffers of the right sizes.
#[derive(Debug)]
pub struct Out<'a> {
    /// What the seat that decides now knows, as the encoder writes it.
    pub observations: &'a mut [f32],
    /// One entry for each action of the game: whether it is legal now. The batch
    /// checks actions with a copy of its own, so a change here allows nothing.
    pub masks: &'a mut [bool],
    /// Who decides now.
    pub seats: &'a mut [i64],
    /// Whether this step ended a game. The columns above then already show the
    /// next one.
    pub done: &'a mut [bool],
    /// The result of each seat in the game that this step ended, and 0 if it
    /// ended none. Whole numbers; the options of the game say how many make one
    /// chip or point.
    pub returns: &'a mut [i64],
    /// If wanted: what each seat saw at the end of the game, one observation for
    /// each seat. **Only rows with `done` are written;** the others keep what
    /// they held before.
    pub finals: Option<&'a mut [f32]>,
}

/// Buffers for one [`Out`], each in table order.
#[derive(Clone, Debug, PartialEq)]
pub struct Rows {
    pub observations: Vec<f32>,
    pub masks: Vec<bool>,
    pub seats: Vec<i64>,
    pub done: Vec<bool>,
    pub returns: Vec<i64>,
    /// Set it to `None` if you do not need it. That saves one view for each seat
    /// and game.
    pub finals: Option<Vec<f32>>,
}

impl Rows {
    pub fn out(&mut self) -> Out<'_> {
        Out {
            observations: &mut self.observations,
            masks: &mut self.masks,
            seats: &mut self.seats,
            done: &mut self.done,
            returns: &mut self.returns,
            finals: self.finals.as_deref_mut(),
        }
    }
}

/// How many numbers the columns have for one table.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Sizes {
    pub observation: usize,
    pub actions: usize,
    pub seats: usize,
}

/// The part of an [`Out`] that belongs to one table.
pub(crate) struct Row<'a> {
    pub observation: &'a mut [f32],
    pub mask: &'a mut [bool],
    pub seat: &'a mut i64,
    pub done: &'a mut bool,
    pub returns: &'a mut [i64],
    pub finals: Option<&'a mut [f32]>,
}

impl Sizes {
    pub fn rows(self, tables: usize) -> Rows {
        Rows {
            observations: vec![0.0; tables * self.observation],
            masks: vec![false; tables * self.actions],
            seats: vec![0; tables],
            done: vec![false; tables],
            returns: vec![0; tables * self.seats],
            finals: Some(vec![0.0; tables * self.seats * self.observation]),
        }
    }

    /// # Panics
    /// If a buffer has the wrong size.
    pub fn check(self, tables: usize, out: &Out<'_>) {
        let check = |name: &str, found: usize, each: usize| {
            assert_eq!(found, tables * each, "size of the buffer {name:?}");
        };
        check("observations", out.observations.len(), self.observation);
        check("masks", out.masks.len(), self.actions);
        check("seats", out.seats.len(), 1);
        check("done", out.done.len(), 1);
        check("returns", out.returns.len(), self.seats);
        if let Some(finals) = &out.finals {
            check("finals", finals.len(), self.seats * self.observation);
        }
    }

    pub fn row<'a>(self, out: &'a mut Out<'_>, table: usize) -> Row<'a> {
        let part = |size: usize| table * size..(table + 1) * size;
        let finals = part(self.seats * self.observation);
        Row {
            observation: &mut out.observations[part(self.observation)],
            mask: &mut out.masks[part(self.actions)],
            seat: &mut out.seats[table],
            done: &mut out.done[table],
            returns: &mut out.returns[part(self.seats)],
            finals: out.finals.as_deref_mut().map(|all| &mut all[finals]),
        }
    }
}
