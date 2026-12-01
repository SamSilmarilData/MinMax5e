---
status: accepted
---

# A Solve is a deterministic job plan; interchangeable executors run it, and only the final result is promised identical

> *Accepted 2026-11-27 (walking-skeleton lock, before any code).*

> *Amended 2026-12-02 (one shape for Candidates and the shown Builds, [#145](https://github.com/SamSilmarilData/MinMax5e/issues/145#issuecomment-7325051225)):* **A `Candidate` holds its lattice entry, so the hashed text nests it.** A `Candidate` in a `JobOut`, and a `Ranked` in the `SolveResult`, hold `entry: lattice::Entry` (the canonical Build and its rows) beside `signature`, in place of their own `build` and `rows`; a row's class picks are `class_picks`. `xhash-jobs` prints each `JobOut` whole, so its text names `entry` and `canonical` where it named `build`, and `class_picks` where it named `classes`; no figure changes. `Merge::new` and `SolveCtx::new` take the Query's grid point from the `Grid` (`Grid::query_point`), and no longer panic over it.

> *Amended 2026-12-01 (S2′ work counters, [#104](https://github.com/SamSilmarilData/MinMax5e/issues/104#issuecomment-7318054306)):* **The counters are a Solve's second output, and the hashed `Work` gains Tape nodes × Lanes.** `solve_with_counters(pack, query, options)` returns the `SolveResult` and the `Counters` (`Merge::counters`): the kit lattice's size (`JobPlan::lattice`: distinct kits, Kit Shapes, and the rows its skyline dropped), the summed `Work`, and the pool's Candidates against grid points × N. `solve` still returns the result alone, and the counters stay outside `SolveResult`, as trajectory figures. `Work` gains `node_lanes`, the Tape nodes × Lanes its Screen passes read (`TapeCache::node_lanes`), which does not depend on what a slot's cache held. `xhash-jobs` prints each `JobOut` whole, so the hashed set grows by it. `mm-cli solve` prints the counters, and `--format ron` prints them as its last field; their snapshot is apart from the result goldens, the CI gate this ADR's "count work, not time" rule asks for. The wall-clock time is printed as advisory and is never asserted.

> *Amended 2026-12-01 (exact finalists, [#103](https://github.com/SamSilmarilData/MinMax5e/issues/103#issuecomment-7316137607)):* **The Exact Job runs after the plan, and the hashed set covers it.** `Job::Exact { finalists }` holds the canonical Builds the result shows. A fifth public function, `finalists(&Merge) -> Job`, builds it once every Screen Job is merged, since the finalists depend on the merged pool. It runs through `run_job` and merges last, at `chunk_ix` equal to the number of planned Jobs. It is not in the `JobPlan`, because the plan is fixed before any result exists. `JobOut` gains `finalists` (each with its SD, Reliability Band and Rulings read), and `Work` gains `exact`. A `Candidate` drops those figures and gains its Build Signature. `xhash-jobs` runs the Exact Job after each one-Build Screen Job and after each Query's plan, so the hashed set still holds each fixture Build's SD, Band and Rulings, and now holds its signature too.

> *Amended 2026-12-01 (the pool over the grid, [#102](https://github.com/SamSilmarilData/MinMax5e/issues/102#issuecomment-7310427316)):* **The incumbent is a figure per grid point, and a Job's result is Candidates.** Each `Bounded` entry carries its bound at every point of the Query's Encounter grid (`GridValues`), and `plan` orders the entries by the bound at the Query's grid point. `run_job(&mut SolveCtx, &Job, hint: &GridValues)` takes the N-th best E merged so far at each grid point (`Merge::incumbents`). It prunes an entry only where its bound is below the incumbent at every grid point, testing each entry on its own. `Merge::new(&Query, &JobPlan, &Options)` keeps the Candidate pool. `JobOut` holds `candidates` (each screened entry in the Job's own top N somewhere, with its E at every grid point) in place of `ranked`, so `xhash-jobs` hashes every grid value of those Candidates. `SolveResult` gains the pool, which `--format ron` leaves out. The argument is in [`crates/mm-solver/src/job.rs`](../../crates/mm-solver/src/job.rs)'s module doc.

> *Amended 2026-12-01 (bounds and branch-and-bound, [#101](https://github.com/SamSilmarilData/MinMax5e/issues/101#issuecomment-7308806755)):* **`run_job` takes the incumbent hint, `plan` orders by bound, and a budget is cut in `plan`.** S3 gives the signatures as `run_job(&mut SolveCtx, &Job, hint: f64)`, the hint being the K-th best E merged so far (`Merge::incumbent`, −∞ before there are K), and `Merge::new(&JobPlan, &Options)`. Each entry of `Screen { entries }` is a `Bounded`: a lattice entry with its kit's tape-free bound at the Query's grid point, ordered by bound descending, then canonical Build, as this ADR orders the plan. A Job prunes an entry, and every later one, once its bound is below the higher of the hint and its own K-th best E (strictly). `Options::budget` counts kits: `plan` keeps only that many entries, by bound, and `JobPlan::unexplored` holds how many it left out and their highest bound, from which `snapshot` gives the result's `Optimality`, "proven" or "best found" with the gap ADR-0057 defines. Kits screened, pruned and unexplored and the bound slack are counted in `Work`, on each `JobOut` and in the `Merge`, outside `SolveResult`: they depend on the hints, so they are trajectory figures, deterministic on `Inline`. `xhash-jobs` prints each `JobOut` whole, so the hashed set grows by each Job's `Work`: a fixture Query's Jobs run as `Inline` runs them, each given the incumbent merged before it, and a one-Build Job is given −∞, so the counters are fixed and the two targets must agree on them, the slack bit for bit. The argument for the prune and the budget is in [`crates/mm-solver/src/job.rs`](../../crates/mm-solver/src/job.rs)'s module doc.

> *Amended 2026-12-01 (projected join, [#100](https://github.com/SamSilmarilData/MinMax5e/issues/100#issuecomment-7297546508)):* **A Screen Job holds kit lattice entries, and the join runs in `plan`.** S2 gives the one `Job` variant as `Screen { entries }`: each entry a distinct kit's canonical Build with its factor classes, in canonical Build order, as ADR-0049's amendment of this date builds them. There are no Join Jobs and no shape affinity yet, since `plan` joins and compiles the rows itself. Each entry is a distinct kit, so the context a slot keeps holds its Tapes only, and the S1 amendment's kit scores go.

> *Amended 2026-12-01 (solve tracer bullet, [#99](https://github.com/SamSilmarilData/MinMax5e/issues/99#issuecomment-7294982808)):* **`mm-solver` exists, and `xhash` hashes its fixed job set.** The four functions are, as S1 builds them: `plan(pack, query, options)`, whose `Options` carry the Job size, so one Query can be planned with different chunkings, the top K and the Ruling Set; `run_job(&mut SolveCtx, &Job)`, with no hint until #89's S3 adds bounds for it to prune with (#101), and a context each executor slot keeps across Jobs for its Tape cache and kit scores (why that is safe: [`crates/mm-solver/src/job.rs`](../../crates/mm-solver/src/job.rs)'s module doc); `merge(&mut Merge, JobOut, chunk_ix)`; and `snapshot(&Merge)`. A Screen Job holds Builds until S2's join gives kits to range over. `xhash` runs the set through `mm-testkit`'s `xhash-jobs`, which loads `TestRules`: a one-Build Screen Job per fixture Build for Nova and for Sustained, `striker-1` included and its exemption gone, and every Job of the fixture Queries' plans; `xtask/xhash.toml` lists them. The fixture-Build route through `mm-cli evaluate` is gone, so a Build's hashed figures are a Job's, E, SD and the Reliability Band at the target AC and the Rulings read; the other Lanes, Time-to-kill, Kill probability and the Round 1 Turn Plan are no longer hashed. The 2026-11-28 and 2026-11-29 amendments' hashed set is replaced by this one; their every-Build-listed rule stands.

> *Amended 2026-12-01 (macOS gate, [#129](https://github.com/SamSilmarilData/MinMax5e/issues/129)):* **`xhash` gates a pull request on the owner's Mac, and CI runs it on `main`.** The 2026-11-28 amendment's "CI runs it in the macOS leg of the test job" now holds for pushes to `main` only. A pull request gets `xhash` and its ignored tests from `cargo xtask mac-gate`, run on the owner's aarch64 Mac, the native target the hash compares with wasm32, with the wasmtime version `ci.yml` pins. It posts the `mac-gate` commit status that branch protection requires. GitHub's macOS runners were the bottleneck at close-out, and the leg had never failed on its own. How the gate runs is in [`xtask/src/mac_gate.rs`](../../xtask/src/mac_gate.rs)'s module doc.

> *Amended 2026-11-30 (solve spec, [#89](https://github.com/SamSilmarilData/MinMax5e/issues/89)):* **From step 5, `xhash` hashes a fixed solve job set, and the fixture-Build route goes.** #89's Gate S1 runs the set natively and under wasmtime through an entry point that loads `TestRules`, unlike `mm-cli`, which loads the 2024 Ruleset only. The set covers `TestRules` content, so `crates/mm-testkit/fixtures/test-only/builds/striker-1.ron` is hashed and its `[[exempt]]` entry in `xtask/xhash.toml` goes: this is the hash route the 2026-11-29 amendment found missing. The 2026-11-28 and 2026-11-29 amendments stand until #89's Gate S1 lands.

> *Amended 2026-11-29 (exempt Builds, #69):* **Every fixture Build is listed in `xtask/xhash.toml`, hashed or exempt.** The test that checks the set now covers every `builds/` directory under `fixtures/`, `test-only/builds/` included. A Build `xtask xhash` cannot evaluate goes in an `[[exempt]]` table with its reason, so it is listed even though it is not hashed. `striker-1` is the first; #74 records the missing hash route for `TestRules` Builds. Each ticket that adds a fixture Build still adds it, as a `[[build]]` or an `[[exempt]]`.

> *Amended 2026-11-29 (TestRules, #27):* **The hashed set is the shared fixture Builds, those under `crates/mm-testkit/fixtures/builds/`.** `mm-cli` runs the 2024 Ruleset only, so a Build only `TestRules` has (`fixtures/test-only/builds/`, such as `striker-1`) cannot be evaluated by `xtask xhash` and is not in the set. Each ticket that adds a shared fixture Build still adds it.

> *Amended 2026-11-28 (retro after #19):* **Scored code does not iterate hash maps.** FxHash hashes in `usize`, so a map's iteration order differs between native (64-bit) and wasm32 even for the same insertions (research 09 errata). Anything iterated lives in a `Vec`, and a map only indexes into it. `clippy.toml` bans `HashMap`'s iterating methods next to the float bans. Some iteration gets past the ban: `for` loops and `into_iter` over a map, `retain` and `extract_if`, and any `HashSet`. Review still checks for these. `xtask/tests/clippy_bans.rs` now checks each `f32`/`f64` ban for both types, and that every `HashMap` ban fails clippy.

> *Amended 2026-11-28 (cross-target result hash, #16):* **Until `mm-solver` exists, the hashed set is fixture Builds, not jobs.** `cargo xtask xhash` builds `mm-cli` for the host and for `wasm32-wasip1`, evaluates every Build listed in `xtask/xhash.toml` with each (the WebAssembly build under wasmtime), and hashes the `--format ron` output with BLAKE3. RON writes floats in Rust's shortest round-trip form, so the text carries every bit of every finite result; NaN payloads are not covered, and scored code should not produce NaN anyway. It exits 1 when the hashes differ, and `--mismatch` changes one digit of a WebAssembly result to show that it does. CI runs it in the macOS leg of the test job with wasmtime 51.0.0, the version research 13 §4 measured with. Each ticket that adds a fixture Build adds it to the set. The synthetic job set in the rule below joins the hash when `mm-solver` arrives (architecture §11, step 5).

> *Amended 2026-11-27 (workspace foundation, #13): the float bans, with sources.*
>
> - **`sqrt` is allowed.** Rust guarantees `f64::sqrt` is "the rounded infinite-precision result … specified by IEEE 754 as `squareRoot` and guaranteed not to change" ([std docs](https://doc.rust-lang.org/std/primitive.f64.html#method.sqrt)), and WebAssembly's `fsqrt` rounds to nearest. It is an IEEE basic operation, so the rule below already allows it. Spec #12's ban on `sqrt` is withdrawn.
> - **`powi` is banned.** Rust documents its precision as "non-deterministic", varying "by platform, Rust version, and … from one invocation to the next". Multiply explicitly.
> - **`f64::max`/`min` are banned outright** in `clippy.toml`, not only "where NaN is possible", because a lint can't tell where NaN is possible. Use explicit comparisons or `total_cmp`.
> - **`mul_add` stays banned** even though Rust guarantees its rounding: a fused result differs from the unfused `a * b + c` used elsewhere, so mixing them changes bits between code paths (research 09 §5, rule 7).
> - **"Transcendentals" means every `f32`/`f64` method whose precision Rust leaves unspecified,** not only the three examples in the rule below: the power, exponential and logarithm families, the trigonometric and hyperbolic functions and their inverses, `cbrt` and `hypot`. `clippy.toml` holds the list, and nothing else repeats it. `xtask/tests/clippy_bans.rs` checks three things: every entry is rejected, each method is banned for both `f32` and `f64`, and the bans #13 names are still present.
> - **Display code may use a banned method, one site at a time.** The rules cover scored code only. A helper that only formats output (for example, `log10` for a log-scale chart axis) may call a banned method under `#[expect(clippy::disallowed_methods, reason = "…")]`, with the reason saying why the value is never scored.

`mm-solver` has no threads, channels or clocks. It exposes four pure functions:

- `plan(pack, query) -> JobPlan`, ordered by (bound descending, canonical key);
- `run_job(ctx, job, hint) -> JobOut`;
- `merge(acc, out, chunk_ix)`, called in chunk order;
- `snapshot(acc)`.

Jobs are serialisable data: join slices, Screen and PoolFill blocks for one Kit Shape, and Exact finalists. Three **executors** run the same plan:

- `Inline`, for tests and oracles;
- `Rayon`, for the native owner's build;
- `WorkerPool`, for the web build (ADR-0045).

Screen jobs are routed by shape affinity, so each worker traces a shape once. Affinity affects speed only. The branch-and-bound incumbent is a monotone **hint**: pruning is strict (`bound < hint`), so a stale hint prunes less but never prunes wrongly.

**Determinism has two levels:**

- **Outcome determinism (guaranteed):** a `Done` result is bit-identical for every executor, thread count and target. [measured: identical at 1–10 threads, and one result hash across native aarch64, `wasm32` and `wasm32`+`simd128`, research 13 §4]
- **Trajectory determinism (not promised):** `BestSoFar` snapshots, progress counts and the state of a cancelled solve depend on scheduling. Tests compare `Done` results only, and the UI never presents an intermediate snapshot as final.

This is stronger than Gurobi, which guarantees repeatability only on the same machine. It holds because scored values use only IEEE-754 basic operations. Rapier ships a WASM build that is deterministic across browsers on the same basis.

**Rules for scored code, CI-enforced:**

- no WASM `relaxed-simd` target feature (its FMA may round once or twice, depending on the host);
- no `f64::mul_add`;
- no transcendentals (`powf`, `exp`, `ln`);
- no `f64::max`/`min` where NaN is possible;
- no fast-math;
- no parallel float sums (ADR-0037);
- `+simd128` is allowed.

**Budgets and performance gates count work, not time.** Beam budgets (ADR-0057) are counted in kits evaluated, like Gurobi's `WorkLimit`, so a budgeted result doesn't depend on the machine. CI performance gates use deterministic counters: tape nodes × lanes, kits screened, prune ratio. Wall-clock benchmarks are advisory and reported with confidence intervals, not best-of-N (Georges et al., OOPSLA 2007), because timings on the M5's mixed cores varied by up to about 1.8× (research 13).

CI runs a **cross-target result hash**: a fixed synthetic job set must hash to the same value natively and under `wasm32-wasip1` with wasmtime.

## Considered Options

- **Solver-owned threading** (rayon inside `mm-solver`). Rejected: the web has no rayon without nightly Rust (ADR-0045), and the solver would need two code paths.
- **Promising identical intermediate snapshots.** Rejected: that would force synchronous rounds and cost the parallel speed-up.
- **Wall-clock budgets.** Rejected: the result would depend on the machine.
- **Per-machine determinism only** (the Gurobi model). Rejected: Share Links (ADR-0020) must reproduce exactly in a friend's browser.

Extends ADR-0037; ADR-0040 is unchanged. Research: [13](../research/13-tape-spike.md), [14](../research/14-prior-art-and-refinements.md), [15](../research/15-problems-ahead-and-methods.md), [09](../research/09-rust-engine-core.md) §5
