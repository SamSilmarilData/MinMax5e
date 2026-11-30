//! The boundaries of an Adventuring Day Model, as the oracles cross them: written here from
//! the model's definition (GLOSSARY.md, **Adventuring Day Model**), not taken from the
//! interpreter or the tracer. Only the names of the boundaries are `mm-engine`'s
//! ([`Boundary`]), so a Tape's boundary nodes can be compared with them. `cargo xtask
//! oracle-day` holds every oracle in this crate to it.

use mm_core::AdventuringDayModel;
use mm_engine::KitShape;
use mm_engine::turn::{Boundary, TurnState};

/// What follows round `round` (from 0) of `day`: the next turn of the same encounter, the
/// next encounter's first turn, after a short rest if the day has one there, or nothing
/// after the last round.
pub fn boundary(day: &AdventuringDayModel, round: u32) -> Boundary {
    let next_round = round + 1;
    if next_round >= day.rounds().get() {
        return Boundary::End;
    }
    let per_encounter = day.rounds_per_encounter().get();
    if !next_round.is_multiple_of(per_encounter) {
        return Boundary::Turn;
    }
    let encounters_done = next_round / per_encounter;
    if day
        .short_rests_after()
        .iter()
        .any(|after| after.get() == encounters_done)
    {
        Boundary::ShortRest
    } else {
        Boundary::Encounter
    }
}

/// Where the day goes after `ended`, a turn that ended in round `round` (from 0): the start
/// of the next round's turn, with that round, or None after the last round.
///
/// Within an encounter the next turn follows. At an encounter's end the next encounter's
/// first turn follows, against a fresh target, after a short rest if the day has one there.
pub fn after(
    shape: &KitShape,
    day: &AdventuringDayModel,
    round: u32,
    ended: TurnState,
) -> Option<(u32, TurnState)> {
    let next = match boundary(day, round) {
        Boundary::End => return None,
        Boundary::Turn => ended.next_turn(),
        Boundary::Encounter => ended.next_encounter(),
        Boundary::ShortRest => ended.next_encounter().short_rest(shape),
    };
    Some((round + 1, next))
}
