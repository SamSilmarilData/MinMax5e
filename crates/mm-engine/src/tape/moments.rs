//! The Moments algebra (architecture §2.4): the backward pass carrying `(E, E²)` of the
//! damage still to come at every Lane, under the mean-optimal Policy (ADR-0017). At a
//! `Decide` it keeps, per Lane, the option with the highest E, ties going to the lowest
//! option index.
//!
//! The fold is ported from `fold` and `eval_tape` in the tape spike
//! (`spikes/tape-spike/src/main.rs`). Each operation is the interpreter's, in its order, so
//! the two give the same bits.

use mm_dice::AcLanes;

use super::{Algebra, NodeIx, Term};
use crate::kit::KitParams;
use crate::tables::{self, level_index, weights};
use crate::turn::Boundary;

/// The Moments algebra over one kit's Kit Params. It shares [`mm_dice::Moments`]'s name, as
/// algebras are named after what they carry (#143); the two files naming both use paths.
#[derive(Debug)]
pub struct Moments {
    /// Per row, the moments of each outcome's damage, in `Outcome::ALL` order.
    rows: Vec<[mm_dice::Moments; 3]>,
    /// Per rider and slot level (as in `RiderParams::by_level`), the moments of its
    /// damage by outcome.
    riders: Vec<Vec<[mm_dice::Moments; 3]>>,
    /// Per row, the odds of each outcome at each Lane, without and with advantage a hit
    /// has granted.
    odds: Vec<[AcLanes<mm_dice::OutcomeOdds>; 2]>,
}

impl Moments {
    /// The algebra reading `params`' terms and odds.
    pub fn new(params: &KitParams) -> Moments {
        Moments {
            rows: tables::row_moments(params),
            riders: tables::rider_moments(params),
            odds: tables::row_odds(params),
        }
    }

    fn term(&self, term: Term) -> mm_dice::Moments {
        match term {
            Term::Row { row, outcome } => self.rows[usize::from(row)][outcome.index()],
            Term::Rider {
                rider,
                slot,
                outcome,
            } => self.riders[usize::from(rider)][level_index(slot)][outcome.index()],
        }
    }
}

impl Algebra for Moments {
    type Value = AcLanes<mm_dice::Moments>;

    fn leaf(&self) -> Self::Value {
        AcLanes::from_fn(|_| mm_dice::Moments::point(0))
    }

    fn edge(&self, terms: &[Term], to: &Self::Value) -> Self::Value {
        terms.iter().rev().fold(*to, |rest, &term| {
            let dealt = self.term(term);
            rest.map(|rest| dealt.add_independent(rest))
        })
    }

    fn chance(&self, row: u8, advantage: bool, outcomes: [Self::Value; 3]) -> Self::Value {
        let odds = &self.odds[usize::from(row)][usize::from(advantage)];
        AcLanes::from_fn(|ac| {
            let weights = weights(odds[ac]);
            let branches: [(f64, mm_dice::Moments); 3] =
                std::array::from_fn(|i| (weights[i], outcomes[i][ac]));
            mm_dice::Moments::mix(&branches)
        })
    }

    fn cross(&self, _boundary: Boundary, next: Self::Value) -> Self::Value {
        next
    }

    fn decide(&mut self, _node: NodeIx, options: Vec<Self::Value>) -> Self::Value {
        pick(&options, &argmax(&options))
    }
}

/// Per Lane, the index of the option with the highest E, ties going to the lowest index.
///
/// # Panics
/// If there are no options.
pub(super) fn argmax(options: &[AcLanes<mm_dice::Moments>]) -> AcLanes<usize> {
    assert!(!options.is_empty(), "ending the turn is always legal");
    AcLanes::from_fn(|ac| {
        (1..options.len()).fold(0, |best, i| {
            if options[i][ac].mean() > options[best][ac].mean() {
                i
            } else {
                best
            }
        })
    })
}

/// Per Lane, the value of the option `choice` names there.
pub(super) fn pick(
    options: &[AcLanes<mm_dice::Moments>],
    choice: &AcLanes<usize>,
) -> AcLanes<mm_dice::Moments> {
    AcLanes::from_fn(|ac| options[choice[ac]][ac])
}
