---
status: accepted
---

# Build enumeration is a projected join: each factor is reduced to its kit contribution before it is combined

> *Accepted 2026-12-01 ([#100](https://github.com/SamSilmarilData/MinMax5e/issues/100#issuecomment-7297546508)), with the amendment below.* `mm_solver::lattice` builds the kit lattice as a projected join, and the differential the last paragraph names is `crates/mm-solver/tests/lattice.rs`: unpruned, the lattice holds every brute-force Build once under its own kit; pruned, its top K equal brute force's on random parts of the fixture pack.

> *Amended 2026-12-03 ([#176](https://github.com/SamSilmarilData/MinMax5e/issues/176#issuecomment-7386646440)):* **An origin-and-feats factor class stores its least member, not its members.** On real content one class holds up to billions of members, so the join keeps each class's least member and lists the rest on demand, for the entries a result shows; a joined row refers to its origin class rather than copying it (`mm_solver::lattice::Origins`). The join is walked one feat slot at a time over states that merge what the slots to come cannot tell apart: feats grouped by kind (category, prerequisite, increase, repeatability), and every ability but Str clamped to what the prerequisites to come read. The projection itself, the class key, is unchanged. The same clamp widens the Base array K-skyband's merge of equal arrays (#154's heads-up on #152). "Intermediate sizes follow distinct kits, not Builds" now holds for the origin stage too. The argument is in [`crates/mm-solver/src/origin.rs`](../../crates/mm-solver/src/origin.rs)'s module doc, and the clamp at the Base arrays in [`base_arrays.rs`](../../crates/mm-solver/src/base_arrays.rs)'s.

> *Amended 2026-12-02 ([#154](https://github.com/SamSilmarilData/MinMax5e/issues/154#issuecomment-7344772722)):* **The Base arrays get a K-skyband before the origin stage.** Arrays are compared on the abilities the pack reads (Str, which compile reads, and each a feat prerequisite names), since no other ability changes a kit or what a Build may take, and an array goes only when K others put K distinct kits above every Build from it. K is the pool size, as at the origin stage, and the skyband applies to every way of making Base arrays, given arrays included. Why raw scores alone are not enough, and the rule that keeps the top K, are in [`crates/mm-solver/src/base_arrays.rs`](../../crates/mm-solver/src/base_arrays.rs)'s module doc.

> *Amended 2026-12-01 ([#100](https://github.com/SamSilmarilData/MinMax5e/issues/100#issuecomment-7297546508)):* **The skyline compares Str alone, as a K-skyband.** A row goes only when K rows equal to it elsewhere stand above it in Str, each with a distinct, higher modifier, so the top K kits survive. Dominance on other columns, such as a weapon with a mastery property over the same weapon without, is not pruned: such dominators can share a kit or tie, so the "Pareto dominance within each class of the other columns" above holds for Str only. Parity is the column the third bullet asks for: before the feats Str is compared as a score, and a dominator counts only while the two modifiers stay apart under every increase still to come. Origin, base array and feats are joined in one stage, since a prerequisite reads the scores the choices before it leave. Equal kits are merged by compiling each joined row's least Build. The argument is in [`crates/mm-solver/src/lattice.rs`](../../crates/mm-solver/src/lattice.rs)'s module doc. The fallback for lattices too large to materialise stays with step 9 (ADR-0057).

At one level, a Build is a tuple of factors: species, background with bonus split and Origin feat, base ability array, class skeleton, feat/ASI multiset, and Loadout. Each factor is **projected** onto what the Combat Kit can observe. Values with equal projections form a **factor class**, and only one representative of each class takes part in the join.

The solver joins factors in stages. After each join it projects, deduplicates, and applies a **skyline** (Pareto dominance within each class of the other columns). It uses Börzsönyi et al.'s operator in its presorted, window-scan form. Legality (prerequisites, multiclass 13s) is a filter applied where its columns first meet.

The output is the **kit lattice**: unique `(ShapeKey, Params)` entries, each with back-pointers to its factor classes.

- **Intermediate sizes follow distinct kits, not Builds.** Equal kits are merged when they are built, not looked up in a memo afterwards. A process-wide shared memo (ADR-0015's amendment) is therefore no longer needed. That matters because Web Workers share no memory (ADR-0045).
- **Back-pointers let the UI name DPR-neutral alternatives.** For each shown Build the solver rebuilds one canonical Build (lowest Content IDs) and lists the other members of each factor class as equivalents, e.g. "any of these 5 species give identical numbers".
- **Parity is a column.** An odd score keeps its option value for a later half-feat, so a 16 is not dominated by a 17 (research 05 §2.2).
- **Fallback for lattices too large to materialise** (three-class curves, ADR-0057): successors are generated lazily in upper-bound order, after any-k ranked enumeration (Tziavelis et al.). DPR doesn't decompose over factors, so the rank is the bound, not the score.

Correctness never depends on how much the join collapses. A differential test compares the projected join against unprojected brute force on small synthetic packs. A projection that misses an interaction fails that test, and the fix is to widen the projection key.

## Considered Options

- **Enumerate Builds, then dedupe kits through a memo** (DashMap). Rejected: the intermediate counts are the Build counts, and on the web each worker would hold its own memo.
- **CP-SAT / MILP over the whole space.** Rejected as in research 05 §3.2: the objective is a nonlinear simulation.
- **Genetic or annealing search.** Rejected: no optimality guarantee (ADR-0016).

Research: [05](../research/05-solver-and-optimization.md), [14](../research/14-prior-art-and-refinements.md)
