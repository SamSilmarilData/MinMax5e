---
status: accepted
---

# The top 3 builds are the best of each Build Signature, re-ranked for diversity

> *Accepted 2026-12-01 ([#103](https://github.com/SamSilmarilData/MinMax5e/issues/103#issuecomment-7316137607)), as amended.* `mm-solver` collapses the Lens's ranking of the Candidate pool at the Query's grid point by Build Signature and re-ranks the winners with MMR, and the exact tier evaluates only the Builds that shows (ADR-0020). The choices this decision left open were made in #103. The signature has four parts: the weapon style is how the weapon is wielded (two-handed, light or one-handed), and the key feats leave out fighting styles, which the weapon style stands for, and feats with no rider or grant. λ is 0.7. Structural and AC-sensitivity similarity are weighted equally, the latter measured by the distance between the curves' directions, since their cosines barely differ. The quality floor is research 05's 90%; when fewer signatures clear it, Lens order fills the list, and each Build shown below the floor carries its relevance and says so, so the floor still keeps weak Builds from passing as chosen. Sidegrades are within a tenth of their card. Under the Robust Lens, relevance is measured in regret. The definitions and reasons live in [`crates/mm-solver/src/diversity.rs`](../../crates/mm-solver/src/diversity.rs). On the fixture pack, the near-duplicate Query's unpruned #2 and #3 share #1's signature and are replaced, and the headline Query's #1 is unchanged (`crates/mm-cli/tests/snapshots/`).

> *Amended 2026-11-27 (note):*
>
> - **Cost of exact selection:** exact k = 3 subset selection over ~50 signature winners is only C(50,3) = 19,600 subsets. "Overkill" below is therefore a judgement about the objective, not about cost. MMR stays the default; exact selection over an explicit objective may be offered.
> - **Order of steps:** diversity runs on whichever lens the user chose (Expected, Reliability or Robust; ADR-0053).

Candidates are collapsed by **Build Signature** (the structural identity of a build, e.g. class split, core feats, and weapon style), keeping only the best of each. The survivors are re-ranked with Maximal Marginal Relevance (Carbonell & Goldstein 1998) using two similarities: structural, and the shape of each build's AC sensitivity curve. A quality floor keeps weak builds out. Collapsed near-duplicates appear as "sidegrades" under each card.

Without this, the spec's "runner-up builds that expose trade-offs" would be trivial variants of the winner, such as the same build with one skill changed. The UI and the cache both depend on the signature definition.

## Considered Options

- Raw top 3. Rejected: trivial variants.
- Clustering the whole candidate pool. Rejected: unstable and opaque.
- Exact max-diversity subset selection. Rejected: overkill for k = 3.

Research: [05](../research/05-solver-and-optimization.md)
