# MinMax5e

A personal build solver for 5th-edition TTRPG characters (Rust, egui). It runs as a native app for the owner and as a WebAssembly build that friends open from an invite link. The design lives in `docs/adr/` (decisions, indexed in `docs/adr/README.md`) and `docs/architecture.md` (the map, with a reading guide at the top), and the research behind it in `docs/research/`. Code is a Cargo workspace; crates are added as the build order in `docs/architecture.md` §11 needs them.

## Project rules

- **Rules data stays local.** 5e.tools data, and anything derived from it (packs, caches, snapshots, generated code), lives only in the local cache outside the repo. The repo is public and holds code, our own encodings, and synthetic fixtures. Rules text in tracked files is either an attributed SRD quote or our own paraphrase. Never quote Corpus prose in an issue, PR, comment or commit message, which `leak-scan` can't see; Content IDs, upstream keys and counts are fine. See ADR-0028.
- **The deployed site is a published artifact.** `dist/` follows the same rules as the repo (ADR-0028). Invite tokens and the signing key live only in Cloudflare Worker secrets, never in tracked files (ADR-0044).
- **ADRs outrank the spec and its tickets.** `docs/spec.md` predates the ADRs, and a ticket can paraphrase an ADR loosely. Where they disagree (data source, tech stack, product name, what a type carries), the ADRs win, and the ticket's amendment records it.
- **Before revisiting a decision**, read the ADR and the research note it cites. Record changes as an amendment or a superseding ADR, never as a silent edit.

## Working on a ticket

- **One session per ticket and per working tree:** `/clear` between tickets; a second session uses `git worktree`, since one changed `.claude/settings.json` under #17's review. `/retro` runs before `/clear`, as it reads the session; its findings are fixed in that session on a `retro-<n>` branch, with no ticket, then reviewed and closed out like one. Near 150k tokens, `/compact` at the next phase boundary, before quality drops.
- **Each ticket gets its own branch** (`<issue>-<slug>`), committed locally while you work: each push to an open PR runs CI (#129). Before the first push, `git fetch` (so `adr-check` sees current main), then run `cargo xtask check`, `cargo xtask lint` (CI's Linux clippy and rustdoc link check) and the tests once with `--no-fail-fast` (one failing binary hides the rest, #99), saving the output to a file. Push and open the PR when review starts, and push each round's fixes together.
- **Before moving or renaming a `pub` item,** run the LSP tool's `findReferences` on it directly, not via a rust-skills wrapper (#76), to see the blast radius.
- **Before review:** post every amendment and heads-up the diff needs, so the spec reviewer reads them (#94's went up after review), and give each ADR or `docs/architecture.md` statement it contradicts a dated amendment in the same commit (#92's took two rounds); search the old wording of each concept the diff moved or narrowed (#120's `error_enum` line), each Current criterion's subject among them (#93's "spike parity"), with `cargo xtask stale --issues "<phrase>"…`, which matches across comment wraps (#92's round 3) and in open issues' text (#94 left #92's heads-ups on #95 and #96 untrue), and its code forms with `git grep`, fix every hit and list the searches in the PR body (stale text reached six reviews); `cargo xtask check` (the fast guards, not one by one); `cargo xtask amendments`, which fails on an amendment no branch commit links (#97's round 1), and whose `--list` prints every URL to link, other tickets' heads-ups included, before the first commit (#101 missed two); run `rust-skills:m15-anti-pattern` once and fix or note its findings, as reviewers don't run it.
- **Rust skills:** the `rust-skills` hook names the ones `xtask/rust-skills.toml` maps to a file on its first edit in a session; load them then. When the same compile error survives two fix attempts, load the matching one of `rust-skills:m01-ownership`, `m03-mutability` or `m04-zero-cost`. `.claude/settings.json` denies the skills the toml skips.
- **Reviews:** read `docs/agents/review.md` before each round; it sizes the round. `/implement-spec` briefs its implementers with `docs/agents/implement-spec.md`.
- **Close-out,** after a clean round: post the ticket summary linking the heads-ups (`docs/agents/issue-tracker.md`); `cargo xtask mac-gate --pr <n>`, which tests its head from any checkout and posts the `mac-gate` status branch protection requires (a later push needs it again); then `gh pr checks <n> --watch --fail-fast > /dev/null && gh pr merge <n> --merge --delete-branch` with `run_in_background` (the watch outlasts a 600 s call, #96), never `;` (retro-19 merged on red; the `merge-guard` hook now refuses it; the redirect keeps the watch's redrawn tables out of context, #91); report done only on green branch CI (`gh run list --branch <b>`; #24 and #26 didn't), and a job `cancelled` with no steps is a runner fault, re-run with `gh run rerun <id> --failed` (#96); then tick the spec's gate, so status lives in issue bodies.

## Agent skills

### Issue tracker

GitHub Issues (SamSilmarilData/MinMax5e). Read `docs/agents/issue-tracker.md` before reading or writing an issue: `--json` forms, templates.

### Triage labels

The five canonical labels. Read `docs/agents/triage-labels.md` to apply one, `docs/agents/writing-tickets.md` to write a ticket.

### Domain docs

Single-context. Read `docs/agents/domain.md` before naming a domain concept.

### Mutation testing

Read `docs/agents/mutation-testing.md` before mutating code to see a gate fail, by hand or with `cargo mutants`: hand mutations leave proptest seeds that block the commit (#93, #101).
