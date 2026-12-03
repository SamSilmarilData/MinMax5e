# 16: S2′ on real content: the kit lattice for the XPHB Fighter and Paladin

Status: research note, 2026-12-03. **Measured** with `cargo xtask corpus-check` on the owner's Apple M5 (16 GB of memory), Rust 1.100.0, on the real Corpus at lock `2c5bc294c6f54b8a`, with every in-scope record encoded or Partial (spec [#152](https://github.com/SamSilmarilData/MinMax5e/issues/152), ticket [#174](https://github.com/SamSilmarilData/MinMax5e/issues/174)). Counts only: no Corpus text, Content ID or ranked Build appears here (ADR-0028). No golden was taken on real content.

## Question

Architecture §12 keeps two S2′ risks open until they are read on real content (§11's step-5 amendment):

1. **Too many distinct kits per Partition.** §6.3 assumed 10⁵–10⁶ for a level-8 single-class Partition.
2. **Bounds too loose to prune.**

Spec #89 measured both on synthetic fixtures. This note reads them on the first real content: the XPHB Fighter and Paladin with all their XPHB subclasses, and every XPHB species, background, feat, weapon and mastery property.

## What was run

`corpus-check` fetches and imports the pinned Corpus, validates the pack, and then runs the four S2′ Queries with `mm-cli solve` built with `--release`, on the `Inline` executor ([`xtask/src/corpus_check.rs`](../../xtask/src/corpus_check.rs)). Each runs under [#176](https://github.com/SamSilmarilData/MinMax5e/issues/176)'s guard, `ceiling::watch`: killed past an 8 GiB footprint (macOS's `phys_footprint`, resident plus compressed memory) or ten minutes.

| Query | Level | Mode | Class | Base arrays | Target |
|---|---|---|---|---|---|
| Q1 | 5 | Nova | any in scope | point buy | Encounter Baseline |
| Q2 | 5 | Sustained | any in scope | point buy | Encounter Baseline |
| Q3 | 8 | Nova | any in scope | point buy | Encounter Baseline |
| Q4 | 8 | Sustained | any in scope | point buy | Encounter Baseline |

Coverage when it ran: 143 records in scope, **75 encoded, 68 Partial, 0 missing, 0 stale**.

## Result: every Query finishes, with few kits and bounds that prune

All four finish well under the ceiling. `corpus-check`'s counters, one column per Query:

| Counter | Q1: L5 Nova | Q2: L5 Sustained | Q3: L8 Nova | Q4: L8 Sustained |
|---|---|---|---|---|
| Distinct kits | 526 | 526 | 647 | 647 |
| Kit Shapes | 14 | 14 | 14 | 14 |
| Origin-and-feats rows the skyline dropped (`dropped`) | 0 | 0 | 0 | 0 |
| Base arrays generated / left after the K-skyband | 191,587 / 61,597 | 191,587 / 61,597 | 191,587 / 61,597 | 191,587 / 61,597 |
| Kits screened | 131 | 125 | 138 | 140 |
| Kits pruned | 395 | 401 | 509 | 507 |
| Prune ratio (screened ÷ kits, ADR-0057) | 24.9% | 23.8% | 21.3% | 21.6% |
| Bound slack, least–largest | 0.000–0.324 | 0.000–0.309 | 0.000–0.302 | 0.000–0.318 |
| Tape nodes × Lanes read | 14,916,096 | 14,432,256 | 18,723,168 | 18,609,024 |
| Pool, Candidates of at most | 45 of 5,760 | 45 of 5,760 | 43 of 5,760 | 43 of 5,760 |
| Finalists evaluated exactly | 3 | 3 | 3 | 3 |
| Wall time, `Inline` | 2.6 s | 2.5 s | 25.2 s | 25.5 s |
| Largest footprint the guard read | 0.89 GiB | 0.89 GiB | 2.38 GiB | 2.34 GiB |

Bound slack is `(bound − E) / bound` over the screened kits at the Query's grid point; no kit is left unexplored in any Query.

- **Distinct kits per Partition are few:** 526 at level 5 and 647 at level 8, two to three orders of magnitude under §6.3's 10⁵–10⁶. Level 8 adds a General feat slot to the Paladin and two to the Fighter, and they add only 121 kits: most feats, backgrounds and every species are DPR-neutral to one another on this pack.
- **The bounds prune:** 75–79% of each Partition's kits are pruned without a Tape pass, and a screened kit's E is at least two thirds of its bound.
- **The wall time is the origin-and-feats join's, not the Screen's.** The Screen reads under 2 × 10⁷ Tape nodes × Lanes for at most 140 kits; at level 8 the time goes in the join's walk over the feat slots (as #176 measured: about 7 × 10⁴ states, each tried with every feat kind and increase). 25 s is outside ADR-0020's live class for a single-class Query at one level.

## What the counts leave out

- **The Kit Shape count is a lower bound.** 69 of the 143 records are Partial (68 when the reading ran; [#173's amendment](https://github.com/SamSilmarilData/MinMax5e/issues/173#issuecomment-7387801623) made one more species Partial), and each unmodelled feature that changes damage would add Kit Shapes once modelled (Action Surge, Superiority Dice, the Channel Divinity options, Faithful Steed's attacks). The kit counts grow with them.
- **The species choice adds no kit.** None of the 29 XPHB species records the import writes changes a number: 7 have empty Encodings and 22 are Partial (8 and 21 when the reading ran), every damage-relevant trait declared unmodelled ([#173's heads-up](https://github.com/SamSilmarilData/MinMax5e/issues/174#issuecomment-7366401241)). So every species is a DPR-neutral alternative of every other, and the counters measure the class, feat and weapon axes only. Modelling a species trait such as a Breath Weapon would add kits per Partition.
- **Ability Score Improvement is enumerated with both its options** ([#172's heads-up](https://github.com/SamSilmarilData/MinMax5e/issues/174#issuecomment-7366555622)): +2 to one ability or +1 to each of two, 21 score outcomes per slot where one option gave 6. The counters above include both, so the origin-and-feats join is as large as the 2024 rules make it.
- **`dropped` is 0 throughout,** as on the fixtures at the default pool (#144's amendment to §12). The origin skyline compares rows equal in every column but Str; on this pack few are, so none is dropped.

## The Base array threshold clamp

[#154's heads-up](https://github.com/SamSilmarilData/MinMax5e/issues/152#issuecomment-7344773821) asked whether to clamp each ability that only prerequisites read at its highest prerequisite threshold. On the real pack the feat prerequisites name all six abilities, so without the clamp the K-skyband compares arrays on all six and keeps every one of point buy's 191,587.

**It was needed, and #176 built it.** Each ability but Str is clamped to what the prerequisites read, and arrays equal under the clamp merge in the K-skyband's first step: **191,587 → 61,597**, about a third, in every Query above. The clamp is applied inside the join too, to the scores carried from slot to slot. #176 measured it together with interning the join's starts, not alone: those two changes took a level-5 Nova Query on point buy from 20 s and 4.8 GiB to 3.4 s and 0.9 GiB. Alone it could not have made the Queries finish (see the history below): the join's members were the cost.

## History: before #176

#174's first reading, on the integration tip before #176, finished no Query. The origin-and-feats join kept every member of each factor class and copied them into every row, so memory followed Builds, not kits, against ADR-0049's "intermediate sizes follow distinct kits, not Builds".

| Run, release build | How it ended |
|---|---|
| L5 Nova, point buy, no guard | footprint about 100 GB (mostly compressed) on the 16 GB machine; the system killed it at 547 s and 567 s (two runs) |
| L5 Nova, standard array, no guard | about 98 GB; killed by the system at 132 s |
| L3 Nova, point buy, no guard | 46 GB at 3 minutes of CPU; stopped by hand |
| The four S2′ Queries, L3 Nova and L5 Nova standard array, under the 8 GiB guard | each passed the ceiling and was killed, at 11–31 s |

A local experiment, never committed, kept only each class's least member, which changes no kit, Kit Shape or E: it finished the level-3 Nova Query on point buy and both level-5 Queries on the standard array with the kit and prune counts above, but not level 5 on point buy nor level 8.

[#176](https://github.com/SamSilmarilData/MinMax5e/issues/176) then rebuilt the join (ADR-0049's amendment of 2026-12-03). Its measured steps, on L5 and L8 Nova with point buy:

1. **Each factor class stores its least member,** and lists the rest on demand for a shown Build (`mm_solver::lattice::Origins`): level 3 in 13.5 s at 1.3 GiB; level 5 in 20 s at 4.8 GiB.
2. **Interned starts and the Base array clamp:** level 5 in 3.4 s at 0.9 GiB.
3. **Listing alternatives stops at a cap** (`mm-cli solve` shows at most 32 origins per Build): level 8 from more than 5 minutes, spent listing members for display, to 31.8 s.
4. **A lexical `below` rule in the walk:** level 8 to 26.3 s; spreading member choices per projection then cut its resident set from 4.15 to 3.10 GB.

The kit, Kit Shape, screened and pruned counts at levels 3 and 5 equal the experiment's, as they must: the changes keep the projected join exact, which `crates/mm-solver/tests/lattice.rs`'s brute-force comparison checks on the fixtures.
