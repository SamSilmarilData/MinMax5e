# MinMax5e architecture

**Reading guide.** Read the sections your ticket needs, not the whole note. To find an ADR, use the [ADR index](adr/README.md).

| Ticket about | Sections |
|---|---|
| The engine, tracing or the Tape | §2, §3, §9 |
| Resources and the adventuring day | §3 |
| Explanations or the Combat Script | §2.6, §2.7 |
| The solver: enumeration, bounds, search | §4, §5, §6 |
| Executors, threads, determinism | §6, §7.2 |
| The protocol, the app shell or the web build | §7 |
| Caching and fingerprints | §1 |
| A crate's contents or dependencies | §8 |
| Tests and oracles | §9 |
| Guards and CI | §8, §11 |
| Fixtures | §11.1, and [the fixtures README](../crates/mm-testkit/fixtures/README.md) |
| What to build next | §11, §12 |

Status: revision 5 (2026-11-27), locked for the walking skeleton. This note is the map. The decisions themselves live in **ADR-0047 to ADR-0057** (current status per ADR in the [ADR index](adr/README.md); §10 is the status at the lock), and in dated amendments to ADR-0006, 0015, 0017, 0018, 0020, 0034, 0037, 0038 and 0045. The evidence is in research [13](research/13-tape-spike.md) (spike measurements), [14](research/14-prior-art-and-refinements.md) (prior art) and [15](research/15-problems-ahead-and-methods.md) (problems ahead and the methods the literature supports). The code is in `spikes/tape-spike/`. Nothing here overrides an ADR. Where the note and an ADR disagree, the ADR wins.

Conventions follow `docs/research/`: **[measured]** cites research 13–15, **[design]** is a proposal, **[estimate]** is arithmetic a spike must confirm. Domain terms are used as `GLOSSARY.md` defines them; the engine terms (Kit Shape, Tape, Occupancy, …) were added to it in this revision.

**Changes in revision 5 (walking-skeleton lock):**

- The ADRs the skeleton depends on are **accepted** (§10 has the status table).
- Crate map conflicts settled (ADR-0034 amendment): ports owned by their lowest consumer, `Inline` in `mm-solver`, `Pack<R>` in `mm-load`, `mm-core` free of `mm-dice`, crates added only when a step needs them, and a `TestRules` ruleset in the testkit.
- The protocol gains `Evaluate`; the CLI joins it at step 7 (ADR-0051 amendment).
- Step 3 prints the Round 1 Turn Plan under the optimal Policy instead of a Combat Script, which needs the tape (§11).
- §11.1 scopes the walking skeleton: content, outputs and the "done" gate.

**Changes in revision 4:**

- Decisions moved into ADRs 0047–0057, with amendments to existing ADRs; §10 maps them.
- **Problems ahead** (§12), each with the method research 15 supports:
  - metamorphic and mutation testing [measured: 6 exact relations, ~57k checks, 0 violations];
  - beam-stack search with a certified gap for three-class curves;
  - a minimax-regret **Robust** lens;
  - **contrastive** #1-vs-#2 explanations;
  - exhaustively enumerated Script rules (OMDT's guarantee within the grammar);
  - deterministic work counters as CI performance gates.

**Changes in revision 3:**

- **BDD-style tape reduction** added: 1.8–2.4× fewer nodes on top of canonicalisation, bit-identical [measured].
- **Occupancy algebra** added (Darwiche's "evaluate up, differentiate down"). It gives exact attribution, exact stat-weight sensitivities, expected resource use, and exact evaluation of any fixed policy [measured], so Screen no longer carries per-source sums.
- **The Combat Script is a fitted rule plus its exact DPR cost**, because simple rules lose 2.3–35% [measured].
- **Determinism hardened:** ban relaxed SIMD and `mul_add`; outcome vs trajectory determinism made explicit (as in Gurobi).
- **Ruling-aware fingerprints** (salsa-style dependency recording), so "what does flipping this Ruling change" is cheap.
- **Skyline presort,** an **any-k fallback**, and a note on exact k = 3 diversity.

Revision 2 had already added resource canonicalisation, demoted kit batching, ruled out Lagrangian pricing, fixed multi-root horizons, and confirmed cross-target bit identity.

---

## TL;DR

The ADRs fix the stack: Rust everywhere, egui for native and web, RON encodings, exact maths, deterministic parallel solving, and invite-gated web delivery. This note fixes **how the hot path runs**, which decides whether "live" is achievable. Four moves, each with its evidence:

1. **Trace each Kit Shape's rotation MDP once into a flat Tape, then read it in several algebras** (ADR-0047). A Combat Kit splits into a *Kit Shape* (structure) and *Kit Params* (numbers), with *Kit Labels* (names, for showing a Turn Plan) beside them. The `legal_steps`/`apply` state machine (ADR-0012) runs once per shape and records a post-order DAG with liveness-based value-slot reuse. Screen moments, exact PMFs, attribution and the test oracles all read that tape. **[measured] 3.4–6.2× faster than per-kit hash-map DP, bit-identical, with 2–16% of nodes live at once. Policy-aware E and SD agree with an independent Monte Carlo within 2σ and 0.2%.**
2. **Clamp resource state to what can still be spent** (ADR-0048). With R turns left and a per-turn spending cap, only the top R slots can matter. The tracer canonicalises at turn boundaries, so states that differ only in unspendable resources merge. **[measured] Exact (bit-identical), up to 21× fewer nodes. The 12-round default adventuring day drops from 4.2 ms to 0.34 ms per kit.** This defuses the risk research 09 ranked largest (spike S2).
3. **Push projections down the enumeration** (ADR-0049). Build enumeration is treated as a relational join of factors (species, origin, abilities, class skeleton, feats, loadout). Each factor is projected onto its *kit contribution*, deduplicated and skyline-pruned **before** the next join. Equal kits are merged when they are constructed, so the web build (no shared memory, ADR-0045) needs no shared memo. It also lets the UI say which choices are DPR-neutral.
4. **The Solve is data** (ADR-0050). `mm-solver` emits a deterministic plan of serialisable Jobs plus an ordered merge. Three interchangeable executors run it: inline, rayon, and the Web Worker pool. The B&B incumbent is a monotone hint. **[measured] Bit-identical at 1–10 threads and across native, WASM and WASM+SIMD128 (one result hash). 4.3–5.5× on the M5's 10 cores. WASM costs 1.0–1.5× native per core.**

Three consequences:

- **Search narrow, pool wide:** only survivors are scored over the full encounter grid, so almost every slider is a lookup.
- **One downward pass explains a result.** The occupancy pass gives exact attribution, exact "what is +1 worth" sensitivities (SimulationCraft gets the same from noisy re-simulation), expected resource use, and the exact cost of any simplified play rule. [measured]
- **The Combat Script tells the truth about simplification.** It shows a short rule together with how much DPR that rule gives up against optimal play. [measured: "smite crits only" loses 17–35% in the synthetic model]

Every move has prior art: arithmetic circuits (Darwiche), ROBDD unique tables (Bryant), MDP minimisation (Givan, Dean & Greig), salsa's red-green caching, skyline queries, VIPER policy extraction, and Rapier's deterministic WASM. [Research 14](research/14-prior-art-and-refinements.md) maps each one to the design.

---

## 1. The pipeline is a compiler

Each stage is a pure function from a fingerprinted input to a fingerprinted output. Caches sit at the stage boundaries.

```
 upstream.lock.toml ─┐
 5e.tools corpus  ───┼─ mm-import ─► Pack<R>              frozen arena, dense Id<R,K>, predicates → bitmasks
 data/rules-*/*.ron ─┘                 │  PackFp = H(lock, encodings, importer version)
                                       ▼
 Query (constraints + Assumption Set) ─ mm-solver::factor ─► Factor tables   projected, deduped, skyline-pruned
                                       │
                         mm-solver::join ─► Kit lattice     unique (ShapeKey, Params) + back-pointers to Builds
                                       │
                         mm-engine::trace ─► Tape            once per ShapeKey: canonicalise → trace → reduce → slots
                                       │
            ┌──────────────────────────┼──────────────────────────────────┐
            ▼                          ▼                                  ▼
   Screen (Moments algebra)    Explain (finalists only)           Oracles (testkit only)
   reduced Tape × Params       Policy → Occupancy: attribution,   Rational, Monte Carlo,
   × 16 AC lanes → E, E²       sensitivities, Script rule + cost; plain (uncanonicalised,
                               Pmf: distributions, TTK            unreduced) tape
            │                          │
            └────────► Pool ─► top-K per grid point ─► Signature collapse ─► MMR ─► view models ─► UI
```

> *Amended 2026-12-01 ([#103](https://github.com/SamSilmarilData/MinMax5e/issues/103#issuecomment-7316137607)):* the pool's Lens ranking at the Query's grid point goes to Signature collapse and MMR, and the exact tier (`Pmf`, the Reliability Band) runs only for the Builds MMR shows, as an Exact Job after the Screen Jobs (ADR-0018's acceptance, ADR-0020's and ADR-0050's amendments).

> *Amended 2026-12-01 ([#100](https://github.com/SamSilmarilData/MinMax5e/issues/100#issuecomment-7297546508)):* the factor tables and the Kit lattice live in one public module, `mm_solver::lattice` (with private `factor`, `origin` and `skyline`), not `mm-solver::factor` and `mm-solver::join`; only the origin-and-feats table is skyline-pruned (§5.2's amendment).

**Fingerprints record what was read, not everything that was available** [design, after salsa]. While compiling a kit and tracing its shape, the engine records which Rulings it actually consulted. `ShapeKey` and `ParamsFp` hash only those Rulings, each the ones read while building its own half (ADR-0052 amendment), which is salsa's dependency recording ([research 14](research/14-prior-art-and-refinements.md)). Two consequences:

- Flipping a Ruling invalidates only the kits that read it. ADR-0006's "show how much DPR flipping this Ruling would change" re-evaluates only the pool entries that depend on it.
- If recompiling yields the same fingerprint, everything downstream is reused (salsa's *backdating*). Pack-derived inputs are high-durability; Query inputs are low-durability.

A hand-rolled fingerprint chain is enough. The `salsa` crate isn't needed, because the pipeline is a fixed DAG of stages rather than an open query graph.

The fingerprint is one 128-bit type, `Fp` (blake3, truncated) [design]. These keys are all `Fp`s or tuples of them: `PackFp`, `RulingsFp`, `ShapeKey`, `KitKey = (ShapeKey, ParamsFp)`, `QueryFp`, and the disk-cache key (ADR-0038). The evaluator is bit-identical across native and WASM [measured], so **the same fingerprints give the same numbers on the owner's Mac and in a friend's browser**. A Share Link (a serialised `Query`) therefore reproduces exact results on the recipient's own data.

---

## 2. Move 1: Kit Shape, Kit Params, and the Tape

### 2.1 The split [design]

| Goes into **Kit Shape** (changes the state graph) | Goes into **Kit Params** (numbers only) |
|---|---|
| attack sources and counts (Attack action, Extra Attack, Light, Nick, Hew, Bonus Action features) | to-hit bonus per attack row, crit threshold |
| for each attack row, which Riders can apply, with their limits, costs and `optional` flag | the damage term per outcome as a distribution (its E and E² read from it): on hit, on crit (dice doubled), Graze value (ADR-0047 amendment of 2026-11-28) |
| resource kinds, their maxima, and their **spend caps** (§3) | save DCs; resistance variants of each damage term |
| weapons in hand, legal swaps, mastery property per weapon | enhancement (+1/+2/+3), flat fighting-style bonuses |
| concentration options, whether pre-combat setup is allowed, the set of horizons | advantage baseline from the Encounter Profile |
| the Rulings read that change legality or branching | the Rulings read that change only numbers |

Rule of thumb: if changing it can change *which states exist or which choices are legal*, it belongs to the shape. Otherwise it is a param.

### 2.2 Tracing [design, measured]

`trace(&KitShape) -> Tape` runs the existing state machine (the TurnState packed into a `u64`, `legal_steps`, `apply`, outcome branching, state merging) over rounds × resources, and records the result:

```rust
/// The rotation MDP of one Kit Shape, recorded once. Nodes are in post-order: children before parents.
pub struct Tape {
    pub nodes: Box<[Node]>,
    pub edges: Box<[Edge]>,
    pub terms: Box<[TermRef]>,   // damage terms read from Params, each tagged with its attribution Source
    pub slot_of: Box<[u32]>,     // liveness-based value-slot assignment (register allocation)
    pub live_slots: u32,         // peak live values: 2–16% of nodes [measured]
    pub roots: Box<[(u8, NodeIx)]>, // one root per horizon N (§2.3)
}
pub enum Node {
    Chance { row: RowIx, adv: AdvSlot, out: [EdgeIx; 3] }, // miss / hit / crit; probabilities come from the lane
    Decide { opts: EdgeRange },                            // optional Rider, swap order, slot level: argmax per lane
    Save   { row: RowIx, out: [EdgeIx; 2] },               // Topple and the like
    Leaf,
}
pub struct Edge { pub to: NodeIx, pub terms: TermRange }
```

- **There is still one legality authority (ADR-0012).** The tape records `legal_steps`/`apply` and does not reimplement them. In the spike, the baseline and the tracer call the same `step()` function [measured].
- **Hooks run only while tracing (ADR-0036),** once per shape. Hook purity is what makes this valid: hooks see `(TurnState, Event)`, never AC or damage.
- **Liveness slot reuse** keeps the working set small. The largest spike tape (74k nodes) needed only 2,245 live slots, so values for 16 lanes fit in L2 [measured]. This also bounds WASM memory.
- **Reduction after tracing** (Bryant's ROBDD rules, applied through a unique table in post-order). Nodes with the same kind and the same (terms, reduced child) edges merge, and pass-through `Decide` nodes are bypassed. Canonicalisation merges states that are equal *by dominance*; reduction merges states that are *structurally identical*. The two stack: **1.8–2.4× fewer nodes after canonicalisation, bit-identical, 0.01–10 ms per shape** [measured, research 14 §A]. Pipeline: `canonicalise (during trace) → reduce → allocate slots`.
- **Two tapes per shape.** The *Screen tape* is canonical and reduced, and carries no labels. The *Script tape* is canonical, not reduced, and labelled with the state predicates the Combat Script may mention. Only finalists need a Script tape.

> *Amended 2026-11-30 ([#95](https://github.com/SamSilmarilData/MinMax5e/issues/95#issuecomment-7278960019)):* the node kinds sketched above gain `Boundary(Boundary)`: an ended turn before the day's end, whose one edge (no step, no terms) crosses to the next turn's start, so round and encounter ends are nodes an algebra sees (`Algebra::cross`). Leaf stays the day's last ended turn. And `evaluate` reads a third Tape per shape, the **plain, unreduced** Tape, for the Pmf pass and the Round 1 Turn Plan under the Policy recorded on it; the Screen tape gives E and SD, and Screen never needs the plain Tape. Why the Pmf pass needs that Tape is in `crates/mm-engine/src/tape/pmf.rs`.

### 2.3 Every horizon, via multi-root tapes [design]

> *Amended 2026-11-30 ([#92](https://github.com/SamSilmarilData/MinMax5e/issues/92#issuecomment-7264546455)):* each root is keyed by the horizon as an Adventuring Day Model, not by a round count as §2.2's `roots: Box<[(u8, NodeIx)]>` sketches. A Nova of N rounds is the day of one N-round encounter with no rest, and the Sustained day gets a root of its own. A node is a state together with the boundaries still to come (turn, encounter end, short rest), so every root shares the sub-DAGs whose rest of the day matches. The Kit Shape's `Horizons` (Nova up to N, and one day) name the roots, and the `ShapeKey` covers them.

A value at round r means "damage over the rounds remaining until the horizon". Canonicalisation (§3) depends on the turns remaining, so a single-root tape for horizon N doesn't contain the fresh-start state for a shorter horizon N′. The fix: trace **one root per supported horizon**. That root is the fresh, full-resource state with N′ turns left, and the sub-DAGs below it are shared. The rounds slider is then a lookup across roots. The extra cost is the nodes unique to each fresh start, and it is paid once per shape.

### 2.4 Algebras [design]

> *Amended 2026-11-30 ([#95](https://github.com/SamSilmarilData/MinMax5e/issues/95#issuecomment-7278960019)):* `PolicyRecord` is the Moments pass that also records its argmax, through `Algebra::decide`, which sees each `Decide` node as it is valued (a backward pass keeps only the roots' values). `Pmf` is a forward pass in `mm-engine`'s `tape` module over `mm-dice`'s `Pmf` type, not an `Algebra`, and `evaluate` runs it on the plain Tape (§2.2's amendment).

A tape is read through an algebra. Each algebra is one small module, and none of them knows about rules:

| Algebra | Pass | Value per slot | Used for |
|---|---|---|---|
| `Moments` | backward | `(E, E²)` × 16 lanes; argmax at `Decide` by E, ties to the lowest option index | Screen tier (ADR-0013, ADR-0017, ADR-0020) |
| `PolicyRecord` | backward | the argmax index per `Decide` node per lane | input to Occupancy and Pmf |
| `Occupancy` | forward, any fixed policy | reach probability per node; expected uses per damage term and per resource unit | attribution, sensitivities, expected resource use, exact value of *any* fixed policy (§2.7) |
| `Pmf` (mm-dice) | forward, policy fixed | unnormalised damage PMF | round/combat distributions, Reliability Band, TTK (cumulative mass ≥ HP per round layer) |
| `Rational` (testkit) | both | BigRational | golden oracle (ADR-0023) |
| `Sample` (testkit) | forward walk over the *state machine* | one trajectory | Monte Carlo oracle; deliberately does not read the tape |

The moment update for independent edge damage D and remaining damage R is `E[(D+R)²] = E[D²] + 2·E[D]·E[R] + E[R²]`. Monte Carlo confirms it under the recorded policy: |z(E)| ≤ 1.67 and SD within 0.17% [measured].

### 2.5 What it costs [measured]

Per kit, all 16 ACs, single thread, canonical tapes, best of runs on the M5:

| Synthetic shape | Nodes | Per kit |
|---|---|---|
| 2 attacks, no resources, 3 rounds | 49 | ≈3–4 µs |
| slots 4/3, 3 rounds | 78 | ≈2–4 µs |
| slots 4/3/3/3/2, 3 rounds | 130 | ≈5 µs |
| slots 4/3/3/3/2, 10 rounds | 3,584 | ≈120 µs |
| slots 4/3/3/3/2, 12 rounds (default adventuring day) | 9,586 | ≈340 µs |

Tracing costs 0.01–1 ms per canonical shape, so **tapes are cached per `ShapeKey`** (in memory, and on disk/OPFS per `PackFp`). Batching several kits of one shape into one lane block adds only 1.2–1.4× [measured]. It is an optional optimisation, not part of the design's spine.

### 2.6 Explaining a result: one downward pass [design, measured]

A Tape is an arithmetic circuit with max nodes, which is Darwiche's compiled form for Bayesian networks: values flow up and derivatives flow down, each in time linear in the circuit. Under the recorded policy, the `Occupancy` pass computes the reach probability of every node and the expected number of uses of every damage term and resource unit. From that one pass:

- **Attribution:** Σ over terms of (uses × term mean, grouped by Source) = E. [measured: relative error ≤ 7.2e-16] Enablers that add no damage (Vex's advantage, Topple's prone, Archery's to-hit) are reported as a **counterfactual delta**, by re-solving with the effect off. They are shown separately and labelled with the method, never mixed into one bar.
- **Sensitivities ("stat weights"):** dE/d(term mean) = expected uses of that term, by the envelope theorem whenever the policy is locally stable. [measured: equals the finite difference to 4 decimals] SimulationCraft's scale factors need extra noisy simulations to estimate the same thing. **+1 to-hit is exactly the neighbouring AC lane** [measured: bit-exact], so "what is +1 to-hit worth" is free. Together these answer "why did this Build win" and "what would one more feat or ASI buy" (Path of Building's node-power idea, research 05 §7).
- **Expected resource use:** for example, "you'll spend 0.2 / 2.2 / 3.0 / 3.0 / 2.0 slots of level 1–5 per day".
- **Exact value of any fixed policy:** this is what prices the Combat Script (§2.7).

Screen therefore carries only (E, E²). Explanation runs for finalists only, at about the cost of one more pass each.

### 2.7 The Combat Script is a fitted rule plus its cost [design, measured]

The optimal policy is a large decision table, and nobody can play it at a table. Simple rules can be expensive [measured, research 14 §C, synthetic 12-round smite model]:

| Rule | DPR lost vs optimal |
|---|---|
| Smite crits only, highest slot | 17.5–35.5% |
| Smite every hit, highest slot | 1.2–8.2% |
| Crit: highest slot; hit: lowest slot | 2.6–5.7% |

So the Script is a search over a small **rule grammar**: outcome (hit/crit), round band, resource predicates and slot level. The engine looks for the *simplest* rule within a tolerance (default ≤ 1% loss), and ADR-0055 records the decision. The grammar is small and pricing a rule exactly takes one Occupancy pass (about 0.2 ms), so rules up to a size limit are **enumerated exhaustively**. That gives OMDT's guarantee (Vos & Verwer, IJCAI 2023: the best policy of bounded size) *within the grammar*, without a MILP. VIPER-style imitation can't make that guarantee. Disagreements with the optimal policy are shown weighted by occupancy × regret. The Script shows the rule, the optimal play, and the loss in plain numbers ("this rule gives up 1.8 DPR"). Agreement rates are not used: a rule can disagree with the optimal choice most of the time and lose almost nothing, because many decisions are near-indifferent [measured].

Rule predicates must be **canonical-invariant**. Canonical states clamp resource counts, so "more slots than turns left" never holds there [measured pitfall]. Predicates such as "at least one slot per remaining turn" or "has a slot of level ≥ k" are safe.

Prior tools spend resources on fixed schedules. DPR Lab, for example, budgets smites "for 12 rounds per day" and assumes Vex gives "advantage on 50% of attacks" ([research 14](research/14-prior-art-and-refinements.md)). Showing the price of that kind of simplification is the product's core claim, made measurable.

---

## 3. Move 2: horizon-bounded resource canonicalisation

### 3.1 The rule [design, measured]

A resource's state only needs to distinguish values that can still change the future. Every resource kind in a Ruleset's economy declares:

```rust
pub struct ResourceDecl {
    pub id: ResourceId,
    pub spend_cap_per_turn: u8,   // 2024 spell slots: 1 (the one-slot rule); Action Surge: 1; ...
    pub ordered: Option<Order>,   // slot levels: a higher unit is never worse for any use (upcasting)
    pub refresh: Refresh,         // Short / Long / PerEncounter
}
```

At every turn boundary the tracer clamps each resource to `cap × turns_left`. For ordered resources it keeps the **highest** units (top R slot levels). States that differ only in units that can no longer be spent then become one node.

| Shape (slots, rounds) | Nodes, plain → canonical | Per kit, plain → canonical |
|---|---|---|
| 4/3/3/3/2, 3 | 1,268 → 130 (9.8×) | 51 → 5 µs |
| 4/3/3/3/2, 10 | 74,173 → 3,584 (20.7×) | 2,552 → 122 µs |
| 4/3/3/3/2, 12 | 118,911 → 9,586 (12.4×) | 4,206 → 339 µs |
| 4/3/3/3/2, 20 | 310,370 → 143,941 (2.2×) | 11,137 → 5,281 µs |

Every result is bit-identical to the plain tape [measured, research 13 §2]. It helps least when the horizon exceeds the slot total (20 rounds with 15 slots). That case stays at a few ms per kit and is handled as a background or cached partition (ADR-0020).

### 3.2 Why this is safe [design]

Soundness rests on the two declared properties. The spend cap bounds how much can still be spent, and the ordering makes the top units dominate. Neither is proved for real content, so:

- **CI differential test:** for every shape in the golden set, and for proptest-generated shapes, the canonical tape equals the plain tape bit for bit.
- A resource whose declaration is wrong fails that test, and the fix is to correct its `ResourceDecl`, not the tracer.
- 2014 rules allow different per-turn spending (a Bonus-Action spell plus a cantrip). That is just a different `spend_cap_per_turn` in `Rules2014`'s economy, so the engine stays edition-agnostic (ADR-0008).

### 3.3 Rejected: Lagrangian day pricing

Research 05 §3.3 suggested pricing resources with shadow prices λ for the adventuring day. Measured on the same shapes [research 13 §2a], the dual is a valid bound (zero violations), but:

- reaching a tight bound costs 193–481 tape evaluations, **more than the exact canonical MDP**;
- at 10–12 rounds it keeps an irreducible 1–3% median (6–11% max) duality gap.

The Adventuring Day Model is therefore solved **exactly**: one canonical MDP over all its rounds, with refresh points at rests. λ stays available only as an optional valid upper bound.

---

## 4. Lanes and "search narrow, pool wide"

### 4.1 Lanes [design, measured]

A **lane** is one kit at one target AC. Every evaluation runs 16 lanes (AC 10–25) through the tape at once. Lanes are independent evaluations with no cross-lane sums, and each lane follows the same operation order as a scalar run. So scalar, auto-vectorised, WASM and WASM+SIMD128 builds all produce the same bits [measured, one result hash across targets]. The rule "parallelise only across candidates" (ADR-0037) is kept, just at the instruction level. SIMD128 is worth about 10% in WASM [measured]: enable it, but don't hand-write intrinsics.

### 4.2 Search narrow, pool wide [design]

| Phase | Lanes evaluated | What |
|---|---|---|
| **Search** (B&B over the kit lattice) | 16 ACs × the user's current advantage/resistance; the user's horizon root | kits that survive their bound |
| **Pool fill** | 16 ACs × advantage {dis, none, adv} × resistance {off, on}; every horizon root | survivors only: the top-N at any search lane |

The pool then holds exact values over the whole ADR-0020 grid, so **AC, rounds, advantage and resistance are lookups** with no message round trip. The interactive worker re-scores only for off-grid inputs: custom HP, save bonuses, Magic Resistance, or a non-default Adventuring Day Model.

For the pool to be exact across the grid, the B&B prune test compares a kit's bound with the incumbent **at every grid point where the kit could still enter the top N**. Bounds are tape-free (§5.3), so computing them over the grid costs little.

**Lenses re-rank the pool and never steer the rotation** (ADR-0053, ADR-0017):

- **Expected** (the default);
- **Reliability** (TTK and Floor, ADR-0025);
- **Robust:** minimax regret over a user-chosen range, e.g. AC 14–20. That is the build whose worst shortfall against the best build *at each grid point* is smallest (Kouvelis & Yu).

The Robust lens answers the "white-room" objection that a ranking holds only at one AC. Over the whole build space it would be a hard problem; over a finite pool on a finite grid it is a re-rank. Diversity (ADR-0018) runs after the chosen lens.

> *Amended 2026-12-01 ([#102](https://github.com/SamSilmarilData/MinMax5e/issues/102#issuecomment-7310427316)):* the table's two phases are one pass. `plan` bounds every kit over the whole grid and orders the search by the bound at the user's grid point. Each Job scores every kit the grid-wide prune test keeps, over the whole grid, so the screened kits fill the pool as the search goes, and no kit is scored twice. Advantage and resistance are Kit Params (ADR-0047's amendment of this date), so they need no new Tape. N is 20, or the number of Builds shown if that is more, and the Robust lens ranks the pool's Candidates. ADR-0053's amendment of this date gives the decision, and [`crates/mm-solver/src/job.rs`](../crates/mm-solver/src/job.rs) and [`crates/mm-solver/src/pool.rs`](../crates/mm-solver/src/pool.rs) hold the argument.

---

## 5. Move 3: enumeration as a projected join

### 5.1 Factors [design]

At one level, a Build is a tuple of factors. Each factor gets a **projection** onto what the kit can observe. Values with equal projections form one **factor class**, and only the class representative takes part in the join:

| Factor | Projection (kit-observable) | Typical collapse |
|---|---|---|
| Species (with lineage) | DPR-relevant Riders and traits | ~40 → ~6 classes (research 05 §1.4) |
| Background + bonus split + Origin feat | ability increases on relevant abilities, plus the feat's kit rows | 112 → tens |
| Base ability array (point buy) | (attack score, secondary score, parity, multiclass-13 flags) | 12,282 → 1–3 on the Pareto front |
| Class skeleton (levels, subclasses, starting class) | chassis rows, resource decls and maxima, feat-slot count | 3,711 end states at L20 with ≤3 classes |
| Feat/ASI multiset | kit rows + final ability profile | K≈15 relevant per slot |
| Loadout + mastery picks | weapon rows after the weapon-dominance collapse | 38 weapons → ~15–20 |

> *Amended 2026-12-02 ([#154](https://github.com/SamSilmarilData/MinMax5e/issues/154#issuecomment-7344772722)):* #153's amendment below is discharged too: point buy and the standard array generate the Base arrays, and the join takes point buy's through the Base array K-skyband (§5.2's amendment of this date). `mm-cli solve` defaults to point buy. The table's "12,282 → 1–3 on the Pareto front" was estimated on Str and parity alone: on the fixture pack, which reads Str alone, point buy's 191,587 arrays fall to 8, one for each Str score, as `crates/mm-cli/tests/solve.rs`'s `by_default_a_solve_takes_every_point_buy_array_and_counts_the_skybands_collapse` pins; the real collapse, where prerequisites read other abilities, is read on real content (#152).

> *Amended 2026-12-02 ([#153](https://github.com/SamSilmarilData/MinMax5e/issues/153#issuecomment-7332741113)):* #98's amendment below is discharged: a Query names how its Base arrays are made (`mm_core::BaseArrays`: point buy, the standard array, or arrays given directly), and the solver and brute force read what it makes. Point buy makes 191,587 arrays, every one spending at most 27 points; the table's 12,282 counts those spending exactly 27 (research 05 §1.4). Both counts are pinned in `crates/mm-core/tests/query.rs`. The fixture Queries give their two arrays, so brute force still covers them; that the join can take point buy's arrays waits for #151's Base array K-skyband (#154).

> *Amended 2026-12-01 ([#89, from #98](https://github.com/SamSilmarilData/MinMax5e/issues/89#issuecomment-7290648252)):* the base ability arrays come from the Query (`base_arrays`, spec.md's custom inputs), not from point buy, until point buy and the standard array become generators of them (step 6): brute force, the join's oracle, could not cover point buy's 12,282 arrays. The legality the join filters is stated in `mm_testkit::brute_force`'s module doc.

> *Amended 2026-12-01 ([#100](https://github.com/SamSilmarilData/MinMax5e/issues/100#issuecomment-7297546508)):* S2's projections keep what compile reads, as [`crates/mm-solver/src/lattice.rs`](../crates/mm-solver/src/lattice.rs)'s module doc lists: the final scores project to the Str modifier, the one score compile reads, and the scores before any feat are kept whole; the Loadout keeps the weapon's dice, properties and mastery property, with no weapon-dominance collapse (§5.2's amendment says why).

### 5.2 The join plan [design]

```
skeleton ⋈ feats            → project to (chassis rows, feat rows, score deltas)  → dedupe → skyline
         ⋈ abilities+origin → project to (attack mod, secondary mod, …)          → dedupe → skyline
         ⋈ loadout          → project to KitShape + Params                        → dedupe → Kit lattice
         ⋈ species          → project (mostly identity)                           → dedupe
```

- **Projection is pushed down.** Intermediate sizes track the number of *distinct kits*, not the number of Builds. Equal kits are merged when they are constructed, so the process-wide `DashMap` from ADR-0015's amendment is no longer load-bearing. That matters because Web Workers share no memory (ADR-0045), so a per-worker memo would recompute shared kits once per worker.
- **The skyline is the dominance pruning from research 05 §2.2,** computed with Börzsönyi et al.'s skyline operator in its presorted form. Sort by a monotone score, then make one window pass, which costs O(n·w) for window size w. Parity is a column, so a 16 is not dominated by a 17 when a half-feat is still possible.
- **Fallback if a lattice is too big to materialise** (three-class curves). Any-k ranked enumeration (Tziavelis et al.) shows how to produce join answers lazily in rank order. DPR doesn't decompose over factors, so the rank here is the *upper bound*: successors are generated on demand in bound order, and nothing below the incumbent is ever materialised.
- **Legality is a filter inside the join.** Prerequisites and multiclass 13s are checked where their columns first meet.
- **Back-pointers.** Each lattice entry keeps compact references to its factor classes. For shown Builds the solver rebuilds one canonical Build (lowest Content IDs) and lists the other class members as **DPR-neutral alternatives**, e.g. "any of these 5 species give identical numbers".

> *Amended 2026-12-03 ([#176](https://github.com/SamSilmarilData/MinMax5e/issues/176#issuecomment-7386646440)):* the origin-and-feats join keeps each factor class's least member and lists the rest on demand, as one class can hold billions on real content, and it clamps every ability but Str to what the prerequisites to come read; the Base array K-skyband compares arrays on that clamp too (ADR-0049's amendment of this date). For a shown Build, `mm-cli solve` lists at most `ORIGINS_LISTED` origin alternatives (`crates/mm-cli/src/solve.rs`, whose doc gives the reason), and says when there are more.

> *Amended 2026-12-02 ([#154](https://github.com/SamSilmarilData/MinMax5e/issues/154#issuecomment-7344772722)):* the origin stage is no longer the only one pruned: before it, the join keeps a **Base array K-skyband** (ADR-0049's amendment of this date), K the pool size. It compares arrays on the abilities the pack reads (Str, which compile reads, and each a feat prerequisite names), since no other ability changes a kit or what a Build may take, and keeps an array unless K others put K distinct kits above every Build from it. Why raw scores alone are not enough, and the rule that keeps the top K, are in [`crates/mm-solver/src/base_arrays.rs`](../crates/mm-solver/src/base_arrays.rs)'s module doc. The work counters show the Base arrays generated and left.

> *Amended 2026-12-01 ([#100](https://github.com/SamSilmarilData/MinMax5e/issues/100#issuecomment-7297546508)):* S2 joins in one stage where the plan above has four (ADR-0049's amendment of this date): background, base array, increases and feats are joined together, since a prerequisite reads the scores before it, and that stage alone is skyline-pruned, by Str, as a K-skyband that keeps the top K; class plus subclass, species and Loadout are then a cross product filtered by the Query's required Content IDs, and each row's least Build is compiled to merge equal kits. Dominance on other columns is not pruned. The argument is in [`crates/mm-solver/src/lattice.rs`](../crates/mm-solver/src/lattice.rs)'s module doc.

### 5.3 Bounds stay tape-free [design]

The tape is cheap (≈2–340 µs per kit), but B&B needs bounds that are cheaper still. Bounds therefore come from research 05 §2.5's relaxations, computed at the factor level with no tape:

- kit relaxation (no action-economy conflicts; every Rider at its best case);
- accuracy relaxation;
- the fractional-knapsack resource relaxation.

Tightening bounds is the main open tuning knob once real content exists (spike S2′).

> *Amended 2026-12-03 (S2′ read on real content, [#174](https://github.com/SamSilmarilData/MinMax5e/issues/174#issuecomment-7387311654)):* real content found the bounds adequate, so tightening them is no longer the main knob. On the XPHB Fighter and Paladin they prune 75–79% of each Partition's kits, slack at most 0.32 ([research 16](research/16-s2-prime-on-real-content.md)). The time now goes in the origin-and-feats join (§12's row "The origin-and-feats join outside the live class").

> *Amended 2026-12-01 ([#101](https://github.com/SamSilmarilData/MinMax5e/issues/101#issuecomment-7308806755)):* S3 bounds each compiled kit, not each factor: `mm_solver::bound(&CombatKit, &Query)`, per Lane of the Query's mode, without a Tape. `plan` already compiles each joined row's least Build to merge equal kits (§5.2's amendment), so a factor-level bound would save no compile. With a whole Build no ability increase is left, so the accuracy relaxation is the roll mode: each attack at the better of normal and advantage odds where a hit can grant advantage. Until the pool covers the Encounter grid (#102), pruning compares at the Query's grid point only. The relaxations and why each holds are in [`crates/mm-solver/src/bound.rs`](../crates/mm-solver/src/bound.rs)'s module doc.

> *Amended 2026-12-01 ([#102](https://github.com/SamSilmarilData/MinMax5e/issues/102#issuecomment-7310427316)):* the bound covers the whole Encounter grid: `mm_solver::bound(&CombatKit, &Grid) -> GridValues`, at every horizon root, advantage state, resistance and Lane. It reads the kit's params at each grid point. The accuracy relaxation takes the better of that point's roll mode and the mode with a hit's advantage added, and the damage terms are already halved under resistance. Pruning compares at every grid point (§4.2's amendment of this date).

### 5.4 Curves (ADR-0016)

The level-DAG DP reuses the factor tables per level. A DP state is a lattice entry plus the path-relevant columns (starting class, feat set). Per-level values come from that level's pool. V\*\_L frontiers are cached by fingerprint (ADR-0038, ADR-0052).

### 5.5 Partitions too big to exhaust (ADR-0057)

Unconstrained curves and all three-class queries (≈10¹³ states) run as **beam-stack search** over the level DAG (Zhou & Hansen, ICAPS 2005). It is a beam per level, plus a stack that records what each beam pruned so the search can backtrack. The search is anytime and, given the budget, **complete**.

- **Certificate:** the gap is (max bound over unexplored nodes − incumbent) / incumbent, the running bound of anytime heuristic search. `Done` reports "proven optimal" or "within x%", and a beam result is never shown as if it were optimal.
- **Budgets count nodes,** not seconds (ADR-0050).
- **Beam stacks are cached** (ADR-0038), so a later query resumes rather than restarts.
- **Prune ratio is logged** per partition. It decides empirically which partitions can be promoted to live.

---

## 6. Move 4: the Solve as data

### 6.1 Jobs, plan, merge [design]

```rust
// mm-solver: no threads, no channels, no clocks.
pub fn plan(pack: &Pack<R>, q: &Query) -> JobPlan;                          // deterministic: (bound desc, key)
pub fn run_job(ctx: &SolveCtx<R>, job: &Job, hint: &Incumbent) -> JobOut;  // pure
pub fn merge(acc: &mut Merge, out: JobOut, chunk_ix: u32);                  // called in chunk order
pub fn snapshot(acc: &Merge) -> SolveSnapshot;                              // best so far, at any moment

pub enum Job {
    Join     { stage: Stage, range: Range<u32> },
    Screen   { shape: ShapeKey, kits: Range<u32> },   // shape-affine: a worker reuses its cached tape
    PoolFill { shape: ShapeKey, kits: Range<u32> },
    Exact    { kit: KitKey, ac: u8 },
}
```

- **Shape affinity.** Jobs for one shape go to the same executor slot first, so each tape is traced once per worker. Affinity changes speed only, because results merge in chunk order.
- **The incumbent is a hint.** A stale hint prunes less but never prunes wrongly (pruning is strict, `bound < hint`). On the web the hint travels by message, which costs work, not correctness.
- **Job size is 10–30 ms** (ADR-0040's web amendment). Use per-thread scratch for tape values (`map_init`): the spike's per-call allocation is what limited small-kit scaling to 4.3× [measured].

> *Amended 2026-12-01 ([#99](https://github.com/SamSilmarilData/MinMax5e/issues/99#issuecomment-7294982808)):* S1 builds the sketch above with these differences, recorded in ADR-0050's amendment of this date: `plan` also takes `Options` (Job size, top K, Ruling Set); `run_job` takes `&mut SolveCtx` and no hint until S3's bounds; `chunk_ix` is a `usize`; `snapshot` returns a `SolveResult`; and the one `Job` variant is `Screen { builds }`, a block of Builds, until S2's join gives kits for `Screen { shape, kits }` to range over.

> *Amended 2026-12-01 ([#100](https://github.com/SamSilmarilData/MinMax5e/issues/100#issuecomment-7297546508)):* S2 gives the `Job` variant as `Screen { entries }`, kit lattice entries in canonical Build order, rather than `Screen { shape, kits }`: `plan` runs the join and merges equal kits itself, so there are no `Join` Jobs and no shape affinity yet (ADR-0050's amendment of this date).

> *Amended 2026-12-01 ([#101](https://github.com/SamSilmarilData/MinMax5e/issues/101#issuecomment-7308806755)):* S3 gives `run_job` its hint as an `f64`, the K-th best E merged so far, rather than an `&Incumbent`; each entry of a Screen Job carries its bound, and `plan` orders them by bound, then canonical Build; `Merge::new` takes the plan, whose `unexplored` field records what a budget left out, and `SolveResult` carries the `Optimality`. ADR-0050's amendment of this date has the details.

> *Amended 2026-12-01 ([#102](https://github.com/SamSilmarilData/MinMax5e/issues/102#issuecomment-7310427316)):* S4 makes the hint a figure per grid point: `run_job(&mut SolveCtx, &Job, hint: &GridValues)`, the N-th best E merged so far at each grid point (`Merge::incumbents`). Each entry of a Screen Job carries its bound at every grid point, a `JobOut` carries Candidates with their E at every grid point, and `SolveResult` carries the Candidate pool. ADR-0050's amendment of this date has the details.

> *Amended 2026-12-01 ([#103](https://github.com/SamSilmarilData/MinMax5e/issues/103#issuecomment-7316137607)):* S5 gives the Exact variant as `Exact { finalists }`, the canonical Builds the result shows, rather than `Exact { kit, ac }`. A fifth function, `finalists(&Merge) -> Job`, builds it after the Screen Jobs merge, and it merges last (ADR-0050's amendment of this date).

### 6.2 Executors [measured where stated]

| Executor | Where | Notes |
|---|---|---|
| `Inline` | tests, `mm-cli --threads 1`, oracles | the determinism reference |
| `Rayon` | native (owner) | `cores − 1` threads; 4.3–5.5× at 10 threads on the M5 [measured]; `AtomicU64` incumbent |
| `WorkerPool` | web (friends) | coordinator + N compute + interactive workers; postcard over transferable `ArrayBuffer`s; one compiled `WebAssembly.Module` (ADR-0045); 1.0–1.5× native per core [measured, Cranelift proxy] |

ADR-0037's snapshot test becomes `Inline` = `Rayon(N)` = `WorkerPool(N)`, plus a **cross-target result hash**: the same fixed synthetic job set must hash to the same value on native and `wasm32` (research 13 §4 does exactly this). Until `mm-solver` exists, `cargo xtask xhash` hashes fixture Build evaluations instead (ADR-0050, amended 2026-11-28).

> *Amended 2026-12-01 ([#99](https://github.com/SamSilmarilData/MinMax5e/issues/99#issuecomment-7294982808)):* `mm-solver` exists, and `xhash` now hashes a fixed solve job set, `xtask/xhash.toml`, run by `mm-testkit`'s `xhash-jobs` (ADR-0050's amendment of this date).

**What is deterministic, and what is not** [design, after Gurobi and Rapier]:

- **Outcome determinism (guaranteed, and here cross-machine):** a `Done` result is identical for any executor, thread count and target. This goes further than Gurobi, which guarantees repeatability only on the same machine. It holds because scored values use only IEEE-754 basic operations.
- **Trajectory determinism (not guaranteed):** the sequence of `BestSoFar` snapshots, progress counts, and what a cancelled solve had reached all depend on scheduling. Tests compare `Done` results only, and the UI never presents an intermediate snapshot as final.
- **Budgets are counted in work, not seconds.** A "stop after X" limit, such as a curve beam's budget, counts evaluated kits, as Gurobi's `WorkLimit` does. A wall-clock limit would make the result depend on the machine.
- **Performance gates count work too.** CI fails on regressions in deterministic counters (tape nodes × lanes, kits screened, prune ratio), which reproduce exactly. Wall-clock benchmarks are advisory and reported with confidence intervals, not best-of-N. Georges et al. (OOPSLA 2007) showed best-of-N comparisons reaching wrong conclusions, and the M5's mixed cores varied up to 1.8× between runs [measured].
- **Banned in scored code (CI-enforced):**
  - the WASM `relaxed-simd` target feature: its FMA may round once or twice depending on the host, so it is deterministic only *locally*;
  - `f64::mul_add`;
  - transcendental functions (`powf`, `exp`, `ln`), as in Rapier's guidance;
  - `f64::max`/`min` on values that might be NaN (use explicit comparisons, as the spike does);
  - fast-math flags.

  *Updated by the 2026-11-27 amendments to ADR-0037 and ADR-0050 (#13):* `powi` is banned too, `max`/`min` are banned in all scored code, `sqrt` is allowed, and "transcendental" covers every method whose precision Rust leaves unspecified. `clippy.toml` holds the full list.

  `+simd128` is allowed: it is deterministic [measured].

### 6.3 Expected Solve times [estimate from measured per-kit costs]

> *Amended 2026-12-03 (S2′ read on real content, [#174](https://github.com/SamSilmarilData/MinMax5e/issues/174#issuecomment-7387311654)):* the kit count is measured, and it is not 10⁵–10⁶. [Research 16](research/16-s2-prime-on-real-content.md) ran `cargo xtask corpus-check`'s four S2′ Queries on the XPHB Fighter and Paladin on `Inline`, single class at one level. A Partition has 526 distinct kits at level 5 and 647 at level 8, a lower bound while 69 of the 143 records are Partial. The Screen reads at most 140 of them, under 2 × 10⁷ Tape nodes × Lanes. Wall time was 2.5–2.6 s at level 5 and 25.2–25.5 s at level 8, at most 2.38 GiB. Almost all of it is the origin-and-feats join's walk, not the Screen's, and level 8 is outside ADR-0020's live class until §12's row "The origin-and-feats join outside the live class" is closed.

| Query | Distinct kits (unknown, S2′) | Native, 9 threads | Web, M5 laptop, 7 workers | Web, iPhone, 3 workers |
|---|---|---|---|---|
| Single class, L8 snapshot, short fight | 10⁵–10⁶ × ≈3 µs | 0.05–0.6 s | 0.1–1 s | 0.3–3 s |
| Paladin-like, L20, adventuring day, B&B keeps 10⁴ | 10⁴ × ≈340 µs | ≈0.7 s | ≈1.5 s | ≈4–6 s |

Both rows are within ADR-0020's "live, with progress" class. The unknown is the kit count per partition, which needs real content.

---

## 7. Runtime topology

### 7.1 One protocol, two transports [design]

The UI always talks to the engine through **messages**, even natively. The protocol is defined once in `mm-app-core::proto`:

```rust
pub enum ToEngine   { Submit { gen: u64, query: Query }, Evaluate { gen: u64, build: Build, assumptions: AssumptionSet },
                      Rescore { gen: u64, enc: Encounter },
                      Import { source: CorpusSource }, Cancel { gen: u64 } }
pub enum FromEngine { Progress { gen: u64, done: u32, of: u32 }, BestSoFar { gen: u64, snap: Arc<SolveSnapshot> },
                      Done { gen: u64, cert: Optimality }, ImportProgress(..), Error { gen: u64, err: EngineError } }
```

- **Native transport:** `crossbeam-channel` carrying the enums directly (no serialisation), plus `ctx.request_repaint()` (ADR-0040).
- **Web transport:** postcard over `postMessage`.
- **Effect:** `mm-gui` view code has no `cfg(target_arch)`, and a scripted message sequence can replay against both transports in CI.
- **`Optimality`** reports "proven optimal" or "best found, gap ≤ x%" (research 05 §6), and the UI always shows which.

### 7.2 Threads and workers

```
 native (owner)                                   web (friends)
 ──────────────                                   ─────────────
 UI thread       egui, lookups into Pool          main thread      egui, lookups into Pool
 coordinator     plan / merge / snapshot          coordinator W    plan / merge / snapshot; import → OPFS
 rayon pool      run_job × (cores − 1)            compute W × N    run_job (tape cache per worker)
 interactive T   off-grid Rescore                 interactive W    off-grid Rescore, holds Pool copy
```

The UI thread never runs solver work on either target (ADR-0043). Grid sliders read the `Arc<Pool>` from the last snapshot, so they cost zero messages.

### 7.3 Ports and adapters

> *Amended 2026-12-02 (corpus importer, [#156](https://github.com/SamSilmarilData/MinMax5e/issues/156)):* until `mm-host` exists at step 8, `mm-cli` holds the native `Fetcher` adapters itself: the folder adapter now, the HTTP one with #161 (spec [#150](https://github.com/SamSilmarilData/MinMax5e/issues/150)'s Adapters decision). They move to `mm-host::native` with step 8.

Each port is owned by its lowest consumer (revision 5, ADR-0034 amendment): `Storage` by `mm-cache`, `Fetcher` by `mm-import`, `Clock` by `mm-app-core`. `mm-host` implements them for `native` (`directories` + `std::fs`, a blocking HTTP client, `Instant`) and `web` (OPFS via `FileSystemSyncAccessHandle`, `fetch` with jsDelivr first, `performance.now()`), keeping `cfg` out of the core. The executor is picked by the shell, not by a port.

---

## 8. Crate map

> *Amended 2026-12-02 (corpus importer, [#156](https://github.com/SamSilmarilData/MinMax5e/issues/156#issuecomment-7348266879)):* `mm-cli`'s commands below gain `lock`, which writes a lock of a folder's Corpus files; the tests and `cargo xtask bump` build their locks with it ([spec #150's amendment](https://github.com/SamSilmarilData/MinMax5e/issues/150#issuecomment-7348269697)).

> *Amended 2026-12-02 (the real Corpus, [#161](https://github.com/SamSilmarilData/MinMax5e/issues/161#issuecomment-7353217473)):* without `--from`, `lock` and `fetch` read the release over HTTP (`mm-cli`'s `http` module), and `cargo xtask corpus-check` runs `fetch`, `import` and `validate-packs` on the committed lock, printing counts only.

> *Amended 2026-11-30 ([#91](https://github.com/SamSilmarilData/MinMax5e/issues/91)):* `mm-engine`'s `trace ★` and `algebra ★` below are one public module, `tape`, with each algebra a submodule of it (ADR-0034's amendment of that date).

This is ADR-0034's workspace with module boundaries filled in. New items are marked ★.

```
crates/
  mm-dice         Pmf, Moments, d20 exact-integer tables, Scratch                       (no deps)
  mm-core         Ruleset, Id<R,K>, Effect DSL, HookDecl, ResourceDecl ★, Build/Choice/
                  Encounter/Ruling, Fp ★, Provenance (ADR-0046), resolved records, Sources
                  (no dependency on mm-dice)
  mm-load         records + RON encodings → Pack<R> (owns the type); predicate → bitmask;
                  coverage; miette diagnostics
  mm-import       fetch + verify + resolve corpus → records → packs (library; native and worker);
                  owns the Fetcher port
  mm-engine       (depends on mm-load for Pack<R>)
                  compile: Build → CombatKit → (KitShape, KitParams, KitLabels) ★, records the Rulings read
                  turn:    TurnState, legal_steps, apply → Illegal(reason)  (pub, for oracles)
                  plan:    TurnPlan; validate (facade) replays one through turn → Illegal(reason)
                  explore: the interpreter's recorded Policy and explored states (facade, for oracles)
                  interp:  hash-map DP over lanes; the permanent differential reference
                  trace ★: KitShape → Tape (canonicalisation, multi-root, liveness slots)
                  reduce ★: unique-table reduction + liveness slot allocation
                  algebra ★: moments | policy | occupancy | pmf
                  explain: occupancy → attribution, sensitivities, resource use;
                           script ★ (rule-grammar search, priced by occupancy); crossover AC
  mm-solver       factor ★ | join ★ | bound | plan ★ | job ★ | merge | pool | diversity | curve
                  | run_inline ★ (the Inline executor)
  mm-cache        Fp-keyed postcard store; owns the Storage port; Tape ★ and Pool entries
  mm-rules-2024   Rules2024: impl Ruleset (economy incl. ResourceDecls) + hooks   (mm-core only)
  mm-rules-2014   Rules2014: impl Ruleset + hooks                                  (mm-core only)
  mm-app-core     Session, proto ★, Rayon executor ★ (`parallel` feature), Clock port, view models
  mm-host ★       native/ and web/ adapters for Storage, Fetcher, Clock; WorkerPool executor
  mm-gui          egui shell, native + wasm32
  mm-worker       web worker binary: coordinator | compute | interactive roles
  mm-cli          solve | evaluate | explain ★ | fetch | import | validate-packs | golden | bench
  mm-testkit      synthetic fixtures ★, TestRules ★, Rational, Sample and replay oracles, proptest strategies,
                  metamorphic relations (used only from integration tests)
xtask/ ★          the repo guards (the README's guard table lists them), and later the dist/
                  content check
spikes/ ★         standalone measurement code (tape-spike), not workspace members
data/rules-2024/**.ron, data/rules-2014/**.ron
web/              index.html, manifest, service worker, _headers, gate Worker (JS), wrangler.jsonc
```

The dependency rules are ADR-0034's, as amended on 2026-11-27, and `xtask deps` is their authority. `mm-host` sits beside the shells, and only binaries depend on it. Crates are created when a build-order step first needs them (§11).

---

## 9. Correctness architecture (ADR-0056)

Most answers have no hand-computable expected value: nobody can compute a 12-round Paladin rotation by hand. That is the *test oracle problem*, and three techniques address it:

1. **Differential testing:** every fast path is checked against an independent slow path (table below).
2. **Metamorphic relations** (Segura et al., *IEEE TSE* 2016): relations between outputs that need no expected value. This domain has exact ones:
   - **option monotonicity:** adding an optional Rider, a resource unit, a round or an attack source never lowers optimal E;
   - **parameter monotonicity:** E is non-increasing in AC, and non-decreasing in to-hit and in damage.

   [measured, research 15 §1: 6 relations, ~57,000 checks, 0 violations] Each Rider and resource kind declares which relations apply to it, because mandatory drawbacks can legitimately lower E.
3. **Mutation testing** (`cargo-mutants` on `mm-dice` and `mm-engine` before each encoding milestone) measures whether 1 and 2 actually check behaviour. A surviving mutant in scoring code is a missing test.

Differential checks, and the spike's result for each one it ran. What each fast path is checked against is ADR-0056's to state, in its differential table and its identities; the one check no ADR states is the Script rule cost, Occupancy under a rule against a brute-force evaluation of that rule.

| Check | Spike result |
|---|---|
| Tape vs interpretation | bit-identical |
| Canonicalisation | bit-identical |
| Moments vs reality | \|z\| ≤ 1.67, SD ≤ 0.17% |
| Threads | bit-identical, N = 1…10 |
| Targets | one result hash |
| Reduction | bit-identical |
| Attribution | ≤ 7.2e-16 relative |
| Sensitivities | equal to 4 decimals |
| To-hit / AC duality | bit-exact |
| Metamorphic relations | 0 violations in ~57k checks |
| Projected join | to do |
| Script rule cost | to do |
| Exact arithmetic | done (step 4, #96) |
| Legality | done (step 4, #96) |

> *Amended 2026-11-30 ([#96](https://github.com/SamSilmarilData/MinMax5e/issues/96#issuecomment-7282295371)):* the two step-4 rows are done, in `mm-testkit`. `Tape × Rational` (`exact_tape`) checks `Tape × Moments` on every Tape, plain and canonical, reduced and not: E against the exact optimum, and E and E² under the Policy the float pass recorded, since options can tie in E exactly and differ in E². An exact forward pass checks `Tape × Pmf` under that Policy on the plain Tape, over a shorter day than the default. The legality replay (`replay::replay_tape`) runs on the unreduced Tapes only, since a reduced Tape's paths do not replay by design (ADR-0047). The golden, relation and Monte Carlo tests run on both the interpreter and the default Tape (`mm_testkit::evaluation`). Each check's argument is in its module doc.

- **Synthetic mini-corpus.** CI never fetches the corpus (ADR-0028), so `mm-testkit` ships a small corpus in 5e.tools *shape* with invented content (`Test Blade|TST`, `"_fixture": "synthetic"`). The whole pipeline (import → pack → solve → snapshot) runs in CI on it.
- **Proptest strategies** generate random Kit Shapes, ResourceDecls and Params for every row of the table above.
- **Golden scenarios** (insta RON) are hand-checked worked examples on synthetic weapons. Real-corpus goldens run only locally (ADR-0028).
- **Rulings matrix.** Each disputed Ruling (ADR-0006) gets a scenario that asserts the DPR delta between its options.
- **Benchmarks** compare ratios (tape vs reference, N threads vs 1) with a pinned thread count. Per-kit times on the M5 varied up to about 1.8× between runs because of P-core vs E-core scheduling [measured].

---

## 10. Decisions recorded

> *Amended 2026-12-02 (step 6 split, [#156](https://github.com/SamSilmarilData/MinMax5e/issues/156)):* **ADR-0009, ADR-0027, ADR-0030 and ADR-0031 are accepted in step 6a**, spec [#150](https://github.com/SamSilmarilData/MinMax5e/issues/150), each by the ticket that implements it, not by 6b or 6c. The table's "accept at step 6" row reads that way.

> *Amended 2026-11-30 (solve spec, [#89](https://github.com/SamSilmarilData/MinMax5e/issues/89)):* **ADR-0054 and ADR-0055 stay Proposed past step 4, until the Occupancy spec.** Step 4 no longer builds Occupancy or the Combat Script (§11's amendment), so nothing exercises them yet. The table's "accept at step 4" row no longer holds: both are accepted by the later spec that builds them. The step 5 row stands, each ADR accepted by the #89 ticket that implements it.

**Status after the walking-skeleton lock (2026-11-27):**

| Status | ADRs |
|---|---|
| Accepted | 0002, 0006, 0007, 0008, 0010–0015, 0017, 0023–0025, 0028, 0029, 0033–0037, 0047, 0048, 0050, 0052, 0056 |
| Proposed, accept at step 4 | 0054, 0055 |
| Proposed, accept at step 5 | 0018, 0020, 0049, 0053 |
| Proposed, accept at step 6 | 0009, 0027, 0030, 0031 |
| Proposed, accept at step 7 | 0026, 0032, 0039, 0040, 0051 (amended) |
| Proposed, accept at step 8 | 0041, 0043, 0044, 0045, 0046 |
| Proposed, accept at step 9 | 0016, 0038, 0057 |

**New ADRs (revision 4):**

| ADR | Decision | Section |
|---|---|---|
| [0047](adr/0047-kit-shapes-and-traced-tapes.md) | Kit Shape / Kit Params; traced, reduced Tapes evaluated over AC lanes | §2 |
| [0048](adr/0048-horizon-bounded-resource-canonicalisation.md) | Resource state clamped to what can still be spent; the adventuring day solved exactly | §3 |
| [0049](adr/0049-enumeration-as-projected-join.md) | Enumeration as a projected join with skyline pruning and DPR-neutral alternatives | §5 |
| [0050](adr/0050-solve-as-deterministic-job-plan.md) | The Solve as a job plan; executors; outcome vs trajectory determinism; work-based budgets and gates | §6 |
| [0051](adr/0051-one-engine-protocol.md) | One message protocol between UI and engine on both targets | §7.1 |
| [0052](adr/0052-fingerprints-record-what-was-read.md) | Fingerprints of what was read (only the Rulings consulted) | §1 |
| [0053](adr/0053-pool-covers-encounter-grid.md) | The pool covers the encounter grid; Expected/Reliability/Robust lenses | §4 |
| [0054](adr/0054-explanations-from-occupancy.md) | Explanations from one occupancy pass, contrastive (#1 vs #2) | §2.6 |
| [0055](adr/0055-combat-script-is-simplest-rule-within-tolerance.md) | The Combat Script is the simplest rule within a tolerance, priced exactly | §2.7 |
| [0056](adr/0056-differential-metamorphic-mutation-testing.md) | Differential, metamorphic and mutation testing | §9 |
| [0057](adr/0057-certified-anytime-search-for-large-partitions.md) | Beam-stack search with a certified optimality gap for large partitions | §5.5 |

**Amended (dated blocks at the top of each):**

- **0006:** cheap Ruling-flip deltas.
- **0015:** shape tapes; dedupe by construction; DashMap optional.
- **0017:** Robust lens; the Script is a priced simplification.
- **0018:** exact k = 3 is cheap; diversity runs after the lens.
- **0020:** grid-wide pool; exact day model; λ-pricing rejected.
- **0034:** new crates and modules.
- **0037:** outcome vs trajectory determinism, and the bans.
- **0038:** fingerprint keys; cached tapes and beam stacks.
- **0045:** measured WASM cost.

**Unchanged and reinforced:**

- **0012:** the tape is a recording; enforced by a replay test.
- **0013:** `Decide` nodes are the outcome-dependent choices.
- **0036:** hooks run only while tracing.

Research 05 §3.3 is contradicted by measurement. That is recorded in the ADR-0020 amendment, and the research note is left unedited.

## 11. Build order (walking skeleton first)

> *Amended 2026-12-03 ([#166](https://github.com/SamSilmarilData/MinMax5e/issues/166#issuecomment-7364005653)):* **CI no longer runs `validate-packs`,** so step 2's gate below records what passed when the step landed, not a check CI still makes. With no `xphb` record in CI the command loaded nothing; `crates/mm-rules-2024/tests/encodings.rs` checks the committed Encodings in its place, and `cargo xtask corpus-check` runs `validate-packs` on the real Corpus locally.

> *Amended 2026-12-03 ([#174](https://github.com/SamSilmarilData/MinMax5e/issues/174#issuecomment-7387311654)):* **6b's gate is met.** The S2′ reading ran on real content (`cargo xtask corpus-check`, [research 16](research/16-s2-prime-on-real-content.md)), and §12's two S2′ rows are decided by its dated amendment of this date.

> *Amended 2026-12-02 (step 6 split, [#156](https://github.com/SamSilmarilData/MinMax5e/issues/156)):* **Step 6 splits into three specs.** 6a, [#150](https://github.com/SamSilmarilData/MinMax5e/issues/150): the Corpus and `mm-import` (fetch, verify, import, the staleness report), on a synthetic corpus in CI and the real one locally. 6b, [#152](https://github.com/SamSilmarilData/MinMax5e/issues/152): the first real Encodings, and reading S2′ on real content, the gate step 5's amendment moved here. 6c, [#151](https://github.com/SamSilmarilData/MinMax5e/issues/151): point buy and the standard array as Base array generators.

> *Amended 2026-11-30 (solve spec, [#89](https://github.com/SamSilmarilData/MinMax5e/issues/89)):* Spec #89 builds steps 4 and 5, and changes both.
>
> - **Step 4 drops Occupancy and the Combat Script** (ADR-0054, ADR-0055), and with them the Script Tape; a later spec builds them. Step 4 is the Screen Tape, read through the Moments, PolicyRecord and Pmf algebras.
> - **Step 5 is single class at one level, on `Inline`.** Multiclass, level curves and beam-stack search stay at step 9.
> - **Step 5 delivers S2′ as work counters:** kits screened, kits pruned, distinct kits and shapes per Partition, and bound slack, snapshotted per fixture Query. **Reading S2′ on the real corpus becomes a step 6 gate,** since only step 6 has real content. §12's two S2′ risk rows stay open until then.

Each step ends with something runnable from `mm-cli`.

1. **`mm-dice` + d20 tables + Rational oracle.** Reproduce research 03 §7.2 on a synthetic greatsword.
2. **`mm-core` (incl. `ResourceDecl`, `Fp`) + `mm-load` + synthetic mini-corpus.** `validate-packs` passes in CI.
3. **Engine interpreter.** `mm-cli evaluate build.ron` prints DPR, the Reliability Band, Time-to-kill and the Round 1 Turn Plan under the optimal Policy. *(Revision 5: the Combat Script moves to step 4+, because ADR-0055 prices it with Occupancy on a tape.)* The interpreter stays as the permanent differential reference (ADR-0056).
4. **Trace (canonical, multi-root) + Moments/Pmf algebras,** with every check in §9 as a test. The spike is the template. Occupancy and the Combat Script (ADR-0054, ADR-0055) follow on the same tape.
5. **Factor tables + projected join + bounds + Screen + top-K + MMR** on `Inline`. `mm-cli solve` answers "L8, Sustained, no multiclass, AC 17". **Run S2′ here:** distinct kits and shapes per partition, and how tight the bounds are.
6. **`mm-import` on the real corpus** (local only), plus the staleness report (ADR-0031).
7. **`mm-app-core` Session + protocol + Rayon + native egui** (research 10 spikes S1–S3).
8. **Web:** `mm-worker`, `mm-host::web`, WorkerPool, Trunk, the gate and the deploy (spikes W1–W4, with W2 now a browser check of research 13 §4).
9. **Curves, disk cache, and 2–3-class beams with optimality certificates.**

### 11.1 The walking skeleton (steps 1–3)

Locked 2026-11-27. The tape spike is **frozen** as evidence, not promoted: the crates are a rewrite, porting specific algorithms (d20 outcome, the moment fold, later `regalloc`/`reduce`) with a pointer back to the spike.

**Crates:** `mm-dice`, `mm-core`, `mm-load`, `mm-engine`, `mm-rules-2024` (economy and `ResourceDecl`s only), `mm-testkit`, `mm-cli`, `xtask`. No hook machinery yet (ADR-0036 is implemented with the first encoding that needs it).

**Synthetic content** (source `tst`, in `crates/mm-testkit/fixtures/`) must express the following, as requirements, built or not. Which fixtures are built, and what each holds, is listed only in [the fixtures README](../crates/mm-testkit/fixtures/README.md).

- a complete Build: a species, background and Origin feat with no combat effect;
- research 03 §7.2's level-5 warrior: Extra Attack, Weapon Mastery, a style that counts 1s and 2s as 3, a 2d6 Heavy weapon with a Graze-like mastery property, and a heavy-weapon feat (+PB on Attack-action hits with a Heavy weapon, and a crit-gated Bonus Action attack), with a Build per row of the note's variant table;
- a half-caster crusader with Extra Attack and an optional smite Rider (Bonus Action, one slot, once per turn, dice doubled on a crit);
- a 1d6 Light weapon with a Vex-like mastery property;
- one Ruling, `R-TST-HEW-BONUS`: whether the crit-gated attack gets the +PB.

The level-5 warrior reproduces research 03 §7.2 end to end; the crusader mirrors the spike's smite model.

**Assumptions:** Nova (rounds 1–2) and Sustained (default Adventuring Day Model: 4 encounters × 3 rounds, short rest after encounter 2, solved as one MDP). Target from ADR-0024 (AC and HP only), overridable.

**CLI:** `mm-cli evaluate <build.ron> [--assumptions] [--ac] [--hp] [--nova-rounds] [--mode nova|sustained|both] [--rulings] [--pack-dir]… [--format text|ron]` and `mm-cli validate-packs`. `compile` already emits `(KitShape, KitParams, KitLabels)` with `ShapeKey`/`ParamsFp` over the Rulings read, so the tape drops in behind the same call at step 4.

**Done** when CI is green (the tests and every guard in the README's guard table that CI runs) and these pass:

1. golden: research 03 §7.2's mean, SD, percentiles and variant table, first in `mm-dice` alone, then through the pipeline;
2. `mm-dice` against BigRational to within 1e-12 relative;
3. Monte Carlo over `mm_engine::turn` (seeded): |z(E)| ≤ 4, SD within 1%, at three ACs;
4. research 15's six metamorphic relations under proptest, plus +1 to-hit = AC − 1 bit for bit;
5. legality: every explored path replays through `apply`; hand-written illegal plans return the expected `Illegal`;
6. the fixtures load and evaluate under `TestRules`; a cross-prefix ID is a load error;
7. malformed fixtures give snapshotted miette diagnostics; coverage is complete;
8. flipping `R-TST-HEW-BONUS` changes the affected keys and DPR by the expected delta, and only those;
9. insta RON goldens of `evaluate --format ron` per fixture Build;
10. `xhash` equal on native and `wasm32-wasip1`.

Spike parity (within 1e-9) is a one-off check recorded in research 13, not a gate.

> *Amended 2026-11-30 ([#93](https://github.com/SamSilmarilData/MinMax5e/issues/93#issuecomment-7266728862)):* spike parity is now a permanent test, per spec #89. The canonical Tape of `crusader-5-sideblade`, the spike's smite model, matches research 13 §6's E and SD at AC 16, within `mm_testkit::tolerance`'s bounds (`the_canonical_tape_matches_the_tape_spikes_smite_model` in `crates/mm-engine/tests/tape.rs`).

## 12. Problems ahead, and the method for each

[Research 15](research/15-problems-ahead-and-methods.md) lists the problems real content and real users will raise. For each, it gives the method with the best support in the literature:

| Problem | Method | Prior art | Recorded in |
|---|---|---|---|
| Wrong encodings with no hand-computable oracle | Metamorphic relations + differential paths + mutation testing | Segura et al. 2016; `cargo-mutants` | ADR-0056 |
| Three-class curves too big to exhaust | Beam-stack search with a running certified gap | Zhou & Hansen 2005; Hansen & Zhou (anytime search) | ADR-0057 |
| Rankings that hold at only one AC | A minimax-regret Robust lens over the pool's grid | Kouvelis & Yu 1997 | ADR-0053 |
| "Why this build?" | Contrastive #1-vs-#2 differences; Crossover AC; DPR-neutral alternatives | Miller 2019 | ADR-0054 |
| An unplayable optimal policy | The simplest rule within tolerance, enumerated and priced exactly | OMDT (Vos & Verwer 2023); VIPER | ADR-0055 |
| Noisy performance numbers | Deterministic work counters gate CI; confidence intervals for timing | Georges et al. 2007 | ADR-0050 |
| Results that differ across devices | IEEE basic operations only; banned operations; outcome vs trajectory | Rapier; WASM relaxed-SIMD notes; Gurobi | ADR-0050 |
| Rules *misread* (an internally consistent but wrong encoding) | Citations and source tiers, Rulings, one golden per encoding, cross-checks against independent calculators | — (needs people) | ADR-0006, 0007, 0056 |

### Risks

> *Amended 2026-12-03 (S2′ read on real content, [#174](https://github.com/SamSilmarilData/MinMax5e/issues/174#issuecomment-7387311654)):* the owner's decision on the two S2′ rows below. [Research 16](research/16-s2-prime-on-real-content.md) ran the four S2′ Queries on the XPHB Fighter and Paladin with `cargo xtask corpus-check`, each under an 8 GiB memory ceiling, after [#176](https://github.com/SamSilmarilData/MinMax5e/issues/176) rebuilt the origin-and-feats join. **Too many distinct kits per Partition is retired** for one class at one level: a Partition has 526 distinct kits in 14 Kit Shapes at level 5 and 647 at level 8, against §6.3's 10⁵–10⁶. The count is a lower bound while 69 of the 143 records are Partial, and multiclass Partitions are read at step 9. **Bounds too loose to prune is retired:** the bounds prune 75–79% of each Partition's kits, with slack at most 0.32, and `dropped` is 0 throughout. **A new row is open:** the join, not the kits, now sets the time, about 25 s for a level-8 Query on `Inline`, outside ADR-0020's live class. Its fallback is [#177](https://github.com/SamSilmarilData/MinMax5e/issues/177).

> *Amended 2026-12-01 ([#144](https://github.com/SamSilmarilData/MinMax5e/issues/144#issuecomment-7320579511)):* on the S2′ rows below. At the default pool of 20, the skyline drops no origin-and-feats row on the fixture pack, so both `mm-cli solve` counter snapshots read `dropped: 0`. Step 6's gate therefore reads `dropped` on the real corpus too, beside distinct kits, bound slack and the prune ratio. Until then, a snapshot of the headline Query's counters at a pool of 3 shows the skyline dropping rows (`at_a_pool_of_3_the_headline_querys_counters_show_the_skyline_dropping_rows` in `crates/mm-solver/tests/lattice.rs`).

| Risk | Status | Fallback |
|---|---|---|
| Rotation MDP too costly per kit (S2) | **Largely retired** [measured]: canonical tapes cost 2–340 µs per kit up to a 12-round day | long horizons beyond the slot total (≈5 ms per kit at 20 rounds) become background/cached partitions |
| A resource violates the canonicalisation assumptions | caught by the canonical == plain test | fix its `ResourceDecl`, or mark it non-canonicalisable |
| Too many distinct kits per partition | **Retired** for one class at one level [measured, research 16]: 526 distinct kits per Partition at level 5 and 647 at level 8 for the XPHB Fighter and Paladin, a lower bound while 69 of 143 records are Partial; multiclass Partitions are read at step 9 | tighter bounds; beam-stack search with a certified gap (ADR-0057) |
| Bounds too loose to prune | **Retired** [measured, research 16]: the bounds prune 75–79% of a real Partition's kits at levels 5 and 8, slack at most 0.32 | a fixed-λ priced tape is a valid, cheap bound [measured valid] |
| The origin-and-feats join outside the live class | **open** [measured, research 16]: about 25 s for a level-8 single-class Query on `Inline`, almost all of it the join's walk, outside ADR-0020's live class | [#177](https://github.com/SamSilmarilData/MinMax5e/issues/177): cut the walk's transitions; then Rayon over background projections (step 7) |
| Browser per-core cost worse than Cranelift's | W2 | the ADR-0045 wasm-threads upgrade path is unchanged |
| A projection misses an interaction | the differential test: projected join vs brute force on small synthetic packs | widen the projection key; correctness never depends on how much the join collapses |

## 13. Glossary

These terms were added to `GLOSSARY.md` ("Evaluation engine") in revision 4, together with **Optimality gap**. Summary:

- **Kit Shape:** the structure of a Combat Kit that determines its rotation state graph (attack sources, Rider slots, resource declarations, swaps, Rulings), without its numbers. _Avoid_: template, archetype.
- **Kit Params:** the numeric part of a Combat Kit (to-hit, damage terms, DCs) that is evaluated over a fixed Kit Shape. _Avoid_: stats.
- **Tape:** the recorded rotation state graph of one Kit Shape, evaluated in different algebras. _Avoid_: trace (the verb that makes it), bytecode.
- **Lane:** one independent evaluation inside a tape pass: one kit at one target AC.
- **Occupancy:** the probability of reaching each state, and the expected number of uses of each damage term and resource, under a fixed policy. _Avoid_: visit counts, heat map.
- **Sensitivity:** the exact change in expected damage per unit change of one Kit Param, read from Occupancy. _Avoid_: stat weight, scale factor (SimulationCraft's noisy estimates).
- **Script rule:** the simplest play rule within the Combat Script tolerance of the optimal policy, shown with its DPR cost. _Avoid_: priority list, APL.
- **Spend cap:** the most units of a resource that can be spent in one turn. Together with the turns remaining, it bounds which resource states are distinguishable.
- **Factor class:** the set of values of one Build factor that project to the same kit contribution. Its members are DPR-neutral alternatives. _Avoid_: equivalence group.
