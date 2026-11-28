//! The boundaries of an Adventuring Day Model, as the oracles cross them: written here from
//! the model's definition (GLOSSARY.md, **Adventuring Day Model**), not taken from the
//! interpreter.

use mm_core::AdventuringDayModel;
use mm_engine::KitShape;
use mm_engine::turn::TurnState;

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
    let next_round = round + 1;
    if next_round >= day.rounds().get() {
        return None;
    }
    let per_encounter = day.rounds_per_encounter().get();
    if !next_round.is_multiple_of(per_encounter) {
        return Some((next_round, ended.next_turn()));
    }
    let encounters_done = next_round / per_encounter;
    let rest_here = day
        .short_rests_after()
        .iter()
        .any(|after| after.get() == encounters_done);
    let next = ended.next_encounter();
    Some((
        next_round,
        if rest_here {
            next.short_rest(shape)
        } else {
            next
        },
    ))
}
