---
status: accepted
---

# Each Kit Shape's rotation is traced once into a reduced Tape and evaluated over AC lanes

> *Accepted 2026-11-27 (walking-skeleton lock, before any code).*

> *Amended 2026-12-01 ([#102](https://github.com/SamSilmarilData/MinMax5e/issues/102#issuecomment-7310427316)):* **Kit Params also carry the Encounter grid point besides AC: the advantage state and the target's resistance.** Neither changes which states exist or which steps are legal, so one Tape per shape serves every grid point. The advantage state is the baseline of every attack roll, and advantage a hit grants combines with it (`KitParams::roll_mode`). Resistance halves each damage term on its own, rounding down. The rules halve the damage of one attack of a type after every modifier, so where two terms would be added first this deals a point less when both totals are odd, and never more (pinned in `crates/mm-dice/tests/pmf.rs`). `compile` gives params at no advantage and no resistance, and `KitParams::at` moves them. `ParamsFp` covers both. The rule and its premises are in [`crates/mm-engine/src/kit/params.rs`](../../crates/mm-engine/src/kit/params.rs)'s module doc.

> *Amended 2026-11-30 ([#96](https://github.com/SamSilmarilData/MinMax5e/issues/96#issuecomment-7282295371)):* **The replay test that keeps the tape a recording of `legal_steps`/`apply` runs on the unreduced Tape,** plain and canonical. Reduction bypasses each pass-through `Decide` and keeps one merged node's steps, so a reduced Tape's paths do not replay; it is held to the unreduced Tape by its roots' values instead (ADR-0056's amendment of this date).

> *Amended 2026-11-30 ([#95](https://github.com/SamSilmarilData/MinMax5e/issues/95#issuecomment-7278960019)):* **The node kinds gain `Boundary`,** an ended turn before the day's end, whose one edge crosses to the next turn's start, so round and encounter ends are nodes an algebra sees. **Reduction is bit-identical for the backward values (E and E²), not for the Pmf pass:** merged nodes reorder its sums. So `evaluate` also traces the plain, unreduced Tape for the Pmf pass and the Round 1 Turn Plan, beside the Screen tape; why is in `crates/mm-engine/src/tape/pmf.rs`.

> *Amended 2026-11-29 (#24):* **A Combat Kit also carries Kit Labels:** a name for each row and rider of its shape, so a Turn Plan can be shown in words. They are neither shape nor params. No result depends on them, so neither fingerprint covers them, and two Builds that differ only in feature names still share a `ShapeKey`.

> *Amended 2026-11-28 (#19):* **Kit Params carry each damage term as its Damage Distribution, not its moments.** The `Pmf` algebra needs the distributions, and moments cannot give them back. The `Moments` algebra reads each term's E and E² from its distribution, so its results are unchanged. `ParamsFp` fingerprints every term by its support and the mass at each total in it, so two terms with equal moments but different spreads no longer share a fingerprint.

A Combat Kit (ADR-0015) is split into a **Kit Shape**, everything that changes which states exist or which choices are legal, and **Kit Params**, the numbers: to-hit, damage-term moments, DCs.

For each shape, the turn state machine (ADR-0012) runs **once** over rounds × resources and records a **Tape**:

- a post-order DAG of `Chance`, `Decide`, `Save` and `Leaf` nodes;
- edges carry damage terms that are read from the Params;
- one root per supported horizon, so every round count is available.

After tracing:

1. **Reduce** the tape. A unique table merges structurally identical nodes and bypasses pass-through `Decide` nodes, which are Bryant's two ROBDD rules.
2. **Allocate value slots** by liveness, so only the live frontier is held in memory.

Every evaluation reads the tape through an **algebra**:

- `Moments` (backward, policy-aware E and E²) for the Screen tier;
- `PolicyRecord`, `Occupancy` (ADR-0054) and `Pmf` for finalists;
- `Rational` and `Sample` (Monte Carlo over the state machine, not the tape) for tests.

Each pass evaluates one kit over **16 lanes** (AC 10–25). Lanes are independent and never sum across each other.

Measured on synthetic kits ([research 13](../research/13-tape-spike.md), [14](../research/14-prior-art-and-refinements.md)):

- **3.4–6.2× faster than per-kit hash-map DP**, bit-identical;
- reduction removes a further **1.8–2.4×** of nodes, bit-identical;
- **2–16% of nodes are live** at once;
- policy-aware E and SD agree with an independent Monte Carlo (|z| ≤ 1.67, SD within 0.17%).

Hooks (ADR-0036) run only while tracing, once per shape. Batching several kits per pass added only 1.2–1.4×, so it is optional. Tapes are cached per `ShapeKey`.

This keeps ADR-0012's single legality authority: the tape is a *recording* of `legal_steps`/`apply`, and a replay test enforces that. It makes the per-kit memo of ADR-0015 a per-shape cache. A Tape is an arithmetic circuit with max nodes, the compiled form Darwiche uses for Bayesian networks: evaluate up, differentiate down.

## Considered Options

- **Per-kit hash-map DP** (the ADR-0015 baseline). Rejected: 3.4–6.2× slower, and per-kit hashing dominates.
- **Batching many kits per shape as SIMD lanes as the main mechanism.** Demoted: measured at only 1.2–1.4×.
- **Symbolic parametric solving** (closed-form rational functions of the params, as in parametric model checking). Rejected: the expression size explodes with `Decide` (max) nodes, and numeric evaluation is already cheap.
- **Labels kept on the reduced tape.** Rejected: reduction merges nodes from different states. A separate unreduced, labelled *Script tape* serves finalists (ADR-0055).

Amends ADR-0015 (memoisation). Research: [13](../research/13-tape-spike.md), [14](../research/14-prior-art-and-refinements.md), [09](../research/09-rust-engine-core.md)
