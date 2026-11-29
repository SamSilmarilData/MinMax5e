//! A kit's fingerprints as the tests compare and snapshot them: the `ShapeKey` and the
//! `ParamsFp`, each as the 32 hex digits an `Fp` prints and serialises as.

use mm_engine::CombatKit;
use serde::Serialize;

/// The `ShapeKey` and the `ParamsFp` of one kit. `mm-cli`'s keys snapshot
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
}
