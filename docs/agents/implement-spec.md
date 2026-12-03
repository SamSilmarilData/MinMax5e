# Implementing a spec on an integration branch

Read when `/implement-spec` builds a spec's tickets on one branch: the orchestrator before its first implementer, and each implementer it briefs. The review side is [`review.md`](review.md)'s "A spec on an integration branch".

## The orchestrator

- **The integration branch** is `<spec>-<slug>`, from current `main`, with no upstream. Each implementer works in its own worktree (`isolation: "worktree"`), on its own `<ticket>-<slug>` branch.
- **The brief is this file**, plus the ticket number, the branch name, the integration tip, and which tickets run beside it. A Context line carries the owner's rulings so far; everything else is a pointer.
- **A notes folder** in the session's scratchpad, `<spec>/notes/`, holds one `<ticket>.md` per implementer: what it built, where, and what a later ticket needs. The first implementer maps the code the later tickets build on; an implementer whose ticket fans out maps who touches what, so parallel tickets keep to their own files.
- **Merging:** an implementer merges the integration tip into its branch before reporting, so its tip fast-forwards the integration branch (`git merge --ff-only`). When the tip moved while it worked, tell it so with the tip's SHA and the notes file that says what its merge must redo.
- **Owner rulings:** a disputed point goes to the owner with the implementer's recommendation, and the ruling is appended to the amendment it belongs to, edited in place, before the next implementer starts on top of it.

## The implementer

1. **Read**, in order: CLAUDE.md, `docs/agents/issue-tracker.md`, [`review.md`](review.md)'s integration-branch section, the spec's body, your ticket with its comments, the ADRs and research notes it cites, and every file in the notes folder.
2. **Start on the integration tip:** confirm your worktree's HEAD is the tip the brief names (`git reset --hard <integration branch>` if not), then `git switch -c <ticket>-<slug>`.
3. **Build** with the `tdd` skill, through the seam the ticket names, loading the rust-skills the hook names.
4. **Post your amendments and heads-ups** yourself, as [`review.md`](review.md)'s integration section asks.
5. **Shared fixtures:** when a ticket beside yours edits the same fixture folder, add your records in files or folders of your own where the fixture's layout allows; a count, snapshot or mirrored folder you both touch is re-derived at merge time, and the notes say how.
6. **Run CLAUDE.md's "Before review" list:** `cargo xtask check`, `cargo xtask lint`, `cargo xtask amendments`, the workspace tests once with `--no-fail-fast` saved to `<scratchpad>/<spec>/<ticket>/test.log`, the stale-text searches, and `rust-skills:m15-anti-pattern` once.
7. **Commit locally,** each `git` command in its own call, messages through `git commit -F`. Push nothing, open no PR, and leave the spec's Gates alone.
8. **Merge the integration tip** into your branch, and rerun the checks if it brought anything in.
9. **Write `<ticket>.md`** in the notes folder, then **report:** branch and tip SHA, amendment and heads-up URLs, the searches run, `m15` findings fixed or deferred, anything you could not do with its exact error, and each point for the owner with your recommendation.
