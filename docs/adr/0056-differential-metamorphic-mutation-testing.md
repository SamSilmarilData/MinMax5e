---
status: accepted
---

# Correctness rests on differential, metamorphic and mutation testing, because most answers have no hand-computable oracle

> *Accepted 2026-11-27 (walking-skeleton lock, before any code).*

Golden tests need a hand-computed expected value, which isn't practical for a 12-round adventuring day or a multiclass rotation. This is the *test oracle problem*. Three techniques cover it.

**1. Differential testing:** every fast path is checked against an independent slow path.

| Fast path | Reference |
|---|---|
| Tape × Moments | hash-map DP over the same `step()` |
| canonical tape | unclamped tape (ADR-0048) |
| reduced tape | unreduced tape |
| Occupancy attribution | E from Moments |
| sensitivities | finite differences |
| Moments | Monte Carlo over the *state machine* |
| floats | BigRational (ADR-0023) |
| projected join | brute force on small synthetic packs (ADR-0049) |
| Rayon / WorkerPool | Inline |
| wasm32 | native (ADR-0050) |
| every tape path | `apply` replay (ADR-0012) |

The spike has already passed the first eight rows that it can run [measured, research 13/14].

**2. Metamorphic relations,** as surveyed by Segura et al. (*IEEE TSE*, 2016). These are relations *between* outputs, so they need no expected value. The domain has exact ones:

- **Option monotonicity:** adding an optional Rider, a resource unit, a round or an attack source never lowers optimal E.
- **Parameter monotonicity:** E is non-increasing in target AC, and non-decreasing in to-hit and in any term's damage.
- **Identities:** E(to-hit + 1, AC) = E(to-hit, AC − 1) bit for bit, and canonical = clamped-off.

[measured, research 15 §1: six relations, about 57,000 checks, 0 violations]

Each Rider and resource kind declares which relations apply to it. Mandatory drawbacks and target-side effects can legitimately lower E. Proptest strategies run the whole relation catalogue on generated kits.

> *Amended 2026-11-30 (legality replay on the unreduced Tape, [#96](https://github.com/SamSilmarilData/MinMax5e/issues/96#issuecomment-7282295371)):* The row "every tape path | `apply` replay" covers every path of the **unreduced** Tape, plain and canonical (`mm_testkit::replay::replay_tape`). A reduced Tape's paths do not replay, by design (ADR-0047's amendment of this date), so the reduced Tape is checked through the "reduced tape | unreduced tape" row instead: its roots agree with the unreduced Tape's bit for bit.

> *Amended 2026-11-29 (one home for the argument, #67):* The argument in the amendment below now lives only in the relation catalogue's module doc ([`crates/mm-testkit/src/relations.rs`](../../crates/mm-testkit/src/relations.rs)); where the two differ, the doc wins. Decision: a Rider kind declares a better roll never worse when it cannot make a worse outcome worth more than a better one, and a declaration may rest on properties of the kit as well as of the kind. Premises: a better roll never makes a miss likelier or a crit less likely; every row and Rider deals at least as much on a crit as on a hit, in E; and a kit has one Attack-action row. The doc names the test that pins each one.

> *Amended 2026-11-29 (what a declaration may rest on, #58):* A better roll (to-hit + 1, AC − 1, and the advantage that more hits grant) only moves chance up from miss to hit to crit: a miss never grows likelier and a crit never less likely. So a Rider kind declares it never worse when it cannot make a worse outcome worth more than a better one. Two consequences refine "each kind declares":
>
> - **A declaration may rest on properties of the kit, not only of the kind.** A mandatory crit Rider that costs a Bonus Action declares AC + 1 and to-hit + 1. A crit that must spend the Bonus Action is still worth at least a hit or a miss. The Bonus Action either of those keeps can go only to a Rider on that roll or a later hit or crit (a miss Rider declares neither relation, so is not in the kit), since a crit's offered attack waits behind the mandatory Rider. With one Attack-action row, the crit's own row triggers that Rider, so the crit can pay for it now. It pays at least as much on a crit, provided every row and Rider deals at least as much on a crit as on a hit, in E. Compiled kits have both properties: one Attack-action row, and crits that double dice. The generated kits have both too, and a relation test checks both. The catalogue's module doc names them. Searches over generated kits, and over hand-shaped kits whose Riders deal less on a crit, found no counterexample. They drew spend caps of 1 and 2, which covers `TestRules`. Without the properties there is no proof, so the declaration is not claimed there.
> - **"Mandatory" means the engine can force it.** The turn state machine never makes a Rider spend a spell slot. So a Rider that costs one is the Policy's choice whatever its `optional` flag says, and it declares as an optional Rider does.
>
> A mandatory hit Rider that costs a Bonus Action stays excluded. One Bonus Action a turn acts as a once-per-turn limit, and a worked kit shows one more AC raising E.

**3. Mutation testing** measures whether the first two actually check behaviour. `cargo-mutants` runs on `mm-dice` and `mm-engine` before each encoding milestone. A mutant that survives in scoring code is a missing test.

**What still needs people:** reading the rules correctly. That is guarded by citations and source tiers (ADR-0007), the Rulings register (ADR-0006), one golden scenario per encoding, and cross-checks against independent DPR calculators on shared cases, keeping in mind that their assumptions differ (research 14).

All of this runs on the synthetic mini-corpus in CI, which never fetches upstream data (ADR-0028).

## Considered Options

- **Goldens only.** Rejected: they can't be computed by hand at realistic sizes.
- **Line coverage as the adequacy metric.** Rejected: it shows what runs, not what is checked.
- **Monte Carlo as the main oracle.** Rejected: noisy. It is kept as one differential reference (ADR-0023).

Research: [15](../research/15-problems-ahead-and-methods.md) §1, [13](../research/13-tape-spike.md), [14](../research/14-prior-art-and-refinements.md), [04](../research/04-rules-engine-architecture.md) §2.8
