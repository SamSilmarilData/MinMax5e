# Coding standards

Read during review. Tooling already enforces formatting, lints (clippy `all` and `pedantic`, with the float and hash-map iteration bans in `clippy.toml`; iteration the ban misses, as ADR-0050's amendment lists, is review's to catch), the crate dependency rules, the wasm32 build, upstream rules data, content kind names against GLOSSARY.md's _Avoid_ lists (avoided words in prose and other identifiers stay with review), comment width, ADR immutability and cross-target bit identity. The README's guard table lists the guards that do it. Review spends its attention on the judgement calls below.

## Where the conventions live

- Workspace, crate boundaries and CI: [ADR-0034](docs/adr/0034-cargo-workspace.md) and its amendments.
- What may be committed: [ADR-0028](docs/adr/0028-no-upstream-bytes-in-public-repo.md).
- Determinism, banned float operations and hash-map iteration: [ADR-0037](docs/adr/0037-deterministic-parallel-solving.md), [ADR-0050](docs/adr/0050-solve-as-deterministic-job-plan.md).
- Toolchain, lints and determinism rules: [research 09](docs/research/09-rust-engine-core.md) §5–6.
- Vocabulary: [GLOSSARY.md](GLOSSARY.md).

## Judgement calls

- **One home per list.** A list held in config, code or a designated README (`clippy.toml`, `deny.toml`, the crate table in `xtask/src/deps.rs`, `xtask/leak-allow.toml`, the guard table in `README.md`, the fixture list in `crates/mm-testkit/fixtures/README.md`) is the single source of truth. Other docs name the categories and point to the file.
- **Deviations travel with their record.** Code that departs from a ticket, a spec or an ADR, including a rename of anything the spec names, carries a dated amendment saying what changed and why. A deviation is ADR-level when an ADR's stated outcome no longer holds, even when another ADR forces it. An ADR's amendment is a dated section in the ADR (`> *Amended YYYY-MM-DD (why):*`, newest first; `cargo xtask adr-check` enforces the form), in the same commit. A spec's or ticket's amendment is a dated comment on its GitHub issue, linked from the message of a commit on the ticket's branch and from the PR body. An amendment written after review is linked from the fix commit; earlier commits stay as they are. The amendment matches the code it describes, and points to other ADRs rather than repeating them.
- **A changed concept changes everywhere it is stated.** When a diff moves or redefines something an ADR, README, glossary entry, CI comment or issue amendment describes, review searches the repo for the old wording, and every statement of it is updated or amended. The search covers the concept's prose form and its code form (type names, tuples, signatures), in docs as well as code.
- **Research errors go to the errata.** A test whose expected value departs from a figure in a research note adds an entry to the Errata in [`docs/research/README.md`](docs/research/README.md); the note itself stays as written; an ADR that states the figure gets a dated amendment.
- **Scope is the ticket's.** Work a ticket defers (to a later ticket or build-order step) is recorded as deferred in an amendment, and a review treats it as done.
- **Tests sit at agreed seams** (spec #12, "Testing Decisions"), assert behaviour through public interfaces, and take expected values from an independent source: a worked example, the spec, a hand-computed literal.
- **Generate the case; don't filter for it.** A proptest that discards most of what it generates (`prop_assume!`, `prop_filter`) aborts with "Too many global rejects" once the case count rises. Ask the strategy for the sizes the test needs (`mm_testkit::strategy::kits_of`), build the case from a generated one (strip a part, set a field, pick an index from those that qualify), and keep `prop_assume!` for gates most generated values pass.
- **Guards parse what they read.** An `xtask` guard that checks Rust code (its items, paths, expressions or attributes, for example) parses it with `syn`, and one that checks TOML or RON parses it with that format's crate. Text patterns are for text: Content IDs, prose, comment widths, and markers searched for in any file, such as the leak scan's banned WASM target feature. ADR-0034 makes an exception: `xtask deps` finds `mm_testkit` uses by searching for the name, skipping `//` comments.
- **A guard is held to its own doc.** A case a guard misses is a breach only when its module doc promises to cover it and such code could plausibly appear in this repo. Any other miss is a judgement call, often answered by a sentence in the doc naming the limit.
- **Floats compare bit for bit or within a stated bound.** The bounds and their sources live in `mm_testkit::tolerance`; a bound written inline is a breach.
