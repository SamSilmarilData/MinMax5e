//! A kit's fingerprints as the tests compare and snapshot them: the `ShapeKey` and the
//! `ParamsFp`, each as the 32 hex digits an `Fp` prints and serialises as.

use mm_engine::{CombatKit, Evaluation};
use serde::Serialize;

/// The `ShapeKey` and the `ParamsFp` of one kit or evaluation. `mm-cli`'s keys snapshot
/// holds one per golden (#70).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Keys {
    pub shape_key: String,
    pub params_fp: String,
}

impl Keys {
    /// The fingerprints of `kit` as compiled.
    pub fn of(kit: &CombatKit) -> Keys {
        Keys {
            shape_key: kit.shape.key().to_string(),
            params_fp: kit.params.fp().to_string(),
        }
    }

    /// The fingerprints `evaluation` reports: those of the kit it evaluated, its shape
    /// grown to the Assumption Set's horizons if it had to be.
    pub fn of_evaluation(evaluation: &Evaluation) -> Keys {
        Keys {
            shape_key: evaluation.shape_key.to_string(),
            params_fp: evaluation.params_fp.to_string(),
        }
    }
}
