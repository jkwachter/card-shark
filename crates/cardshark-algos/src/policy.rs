//! A policy over the information states of one flat tree, and the names of
//! the solvers that make one (page of names, version 3).
//!
//! Row `i` belongs to information state `i` of the tree, so an index means
//! something only with that tree's keys (clash 4). A policy therefore carries
//! [`TreeId`], and whoever reads rows checks it first with
//! [`TabularPolicy::check`].

use std::fmt;

use cardshark_core::tree::{InfoStateIndex, TreeHandle};

/// A solver. Each name fixes its method and parameters for good; a new
/// setting gets a new name.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Algorithm {
    CfrPlus,
    Dcfr,
    PcfrPlus,
    HsDcfr30,
    EsMccfr,
}

impl Algorithm {
    pub const ALL: [Algorithm; 5] = [
        Self::CfrPlus,
        Self::Dcfr,
        Self::PcfrPlus,
        Self::HsDcfr30,
        Self::EsMccfr,
    ];

    /// The name in Python and in files.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::CfrPlus => "cfr+",
            Self::Dcfr => "dcfr",
            Self::PcfrPlus => "pcfr+",
            Self::HsDcfr30 => "hs-dcfr-30",
            Self::EsMccfr => "es-mccfr",
        }
    }
}

/// Which tree a policy belongs to: the number of information states, the
/// width of a row, and a 64-bit FNV-1a digest of all keys in index order.
/// It names the space of information states, not the variant: two variants
/// with the same keys (Kuhn with another ante, say) share it, so a policy can be
/// evaluated under the other on purpose. Not a defence against forgery, only
/// against a mix-up.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TreeId {
    states: usize,
    width: usize,
    digest: u64,
}

impl TreeId {
    pub fn of(tree: &TreeHandle) -> TreeId {
        let mut digest = 0xcbf2_9ce4_8422_2325_u64;
        let mut eat = |bytes: &[u8]| {
            for &byte in bytes {
                digest = (digest ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3);
            }
        };
        for index in (0..).take(tree.info_state_count()) {
            let key = tree.info_state_key(index);
            eat(&(key.len() as u64).to_le_bytes());
            eat(key);
        }
        TreeId {
            states: tree.info_state_count(),
            width: tree.action_count(),
            digest,
        }
    }
}

/// Why a policy was refused.
#[derive(Clone, Debug, PartialEq)]
pub enum PolicyError {
    /// The probabilities do not have one row of `width` for each information state.
    Shape { expected: usize, given: usize },
    /// A row is not a distribution over the legal actions of its information state.
    Row {
        index: InfoStateIndex,
        problem: &'static str,
    },
    /// The policy was made for another tree.
    OtherTree,
}

impl fmt::Display for PolicyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Shape { expected, given } => write!(f, "the policy has {given} numbers, but must have {expected}: one row for each information state and one column for each action"),
            Self::Row { index, problem } => write!(f, "row {index} {problem}"),
            Self::OtherTree => write!(f, "the policy was made for another tree: its information states differ"),
        }
    }
}

impl std::error::Error for PolicyError {}

/// A probability for every action at every information state of one tree,
/// row by row in index order, 0 where an action is not legal.
#[derive(Clone, Debug, PartialEq)]
pub struct TabularPolicy {
    tree: TreeId,
    probs: Vec<f64>,
    algorithm: Option<Algorithm>,
    iterations: Option<u64>,
    seed: Option<u64>,
}

impl TabularPolicy {
    /// Checks every row once: numbers from 0 to 1, 0 at illegal actions, and
    /// a sum within 1e-9 of 1. Rows are kept as given, not normalised.
    pub fn new(tree: &TreeHandle, probs: Vec<f64>) -> Result<TabularPolicy, PolicyError> {
        let id = TreeId::of(tree);
        if probs.len() != id.states * id.width {
            return Err(PolicyError::Shape {
                expected: id.states * id.width,
                given: probs.len(),
            });
        }
        for (index, row) in (0..).zip(probs.chunks(id.width.max(1))) {
            let legal = tree.info_state_actions(index);
            let problem = if row.iter().any(|p| !(0.0..=1.0).contains(p)) {
                Some("has a number that is not from 0 to 1")
            } else if row
                .iter()
                .enumerate()
                .any(|(a, &p)| p != 0.0 && !legal.iter().any(|l| l.index() == a))
            {
                Some("gives an illegal action a probability above 0")
            } else if (row.iter().sum::<f64>() - 1.0).abs() > 1e-9 {
                Some("does not add up to 1 within 1e-9")
            } else {
                None
            };
            if let Some(problem) = problem {
                return Err(PolicyError::Row { index, problem });
            }
        }
        Ok(TabularPolicy {
            tree: id,
            probs,
            algorithm: None,
            iterations: None,
            seed: None,
        })
    }

    /// Each legal action with the same probability.
    pub fn uniform(tree: &TreeHandle) -> TabularPolicy {
        let width = tree.action_count();
        let mut probs = vec![0.0; tree.info_state_count() * width];
        for (index, row) in (0..).zip(probs.chunks_mut(width.max(1))) {
            let legal = tree.info_state_actions(index);
            for action in legal {
                row[action.index()] = 1.0 / legal.len() as f64;
            }
        }
        TabularPolicy {
            tree: TreeId::of(tree),
            probs,
            algorithm: None,
            iterations: None,
            seed: None,
        }
    }

    /// Records how the policy was made; every `Evaluation` of it copies this.
    pub fn made_by(
        mut self,
        algorithm: Algorithm,
        iterations: u64,
        seed: Option<u64>,
    ) -> TabularPolicy {
        (self.algorithm, self.iterations, self.seed) = (Some(algorithm), Some(iterations), seed);
        self
    }

    /// Refuses a tree other than the one the policy was made for. Call it
    /// before reading rows with that tree's indices.
    pub fn check(&self, tree: &TreeHandle) -> Result<(), PolicyError> {
        if TreeId::of(tree) == self.tree {
            Ok(())
        } else {
            Err(PolicyError::OtherTree)
        }
    }

    /// The row of information state `index`, `action_count` wide. Panics if
    /// `index` is out of range.
    pub fn row(&self, index: InfoStateIndex) -> &[f64] {
        let width = self.tree.width;
        &self.probs[index as usize * width..(index as usize + 1) * width]
    }

    pub fn probs(&self) -> &[f64] {
        &self.probs
    }

    pub fn tree(&self) -> TreeId {
        self.tree
    }

    pub fn algorithm(&self) -> Option<Algorithm> {
        self.algorithm
    }

    pub fn iterations(&self) -> Option<u64> {
        self.iterations
    }

    pub fn seed(&self) -> Option<u64> {
        self.seed
    }
}
