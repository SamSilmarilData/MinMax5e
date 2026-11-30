# Writing tickets

Read when you write a ticket, or before you mark one `ready-for-agent`.

## The body

- **The body starts with a `## Current criteria` block:** the acceptance criteria as they now stand, as a checklist. It is the criteria's one home, so the body has no separate Acceptance criteria section. When an amendment changes a criterion, the block is edited in place and the change dated and linked, as [`issue-tracker.md`](issue-tracker.md#current-criteria) shows. #27's body was effectively replaced by eight heads-up comments its implementer had to reconcile.
- **Each criterion names the fixture or encoding it relies on,** by its path under `crates/mm-testkit/fixtures/` or its Content ID. A criterion that names none can't be checked before work starts.
- A parent spec's body has a `## Gates` checklist instead, as `issue-tracker.md` shows.

## Before `ready-for-agent`

Check a criterion that names a signature or a type against `main` and the spec's Gate order: each input it needs exists by the ticket's turn, or the criterion names the earlier ticket that adds it, and a smell it fixes is still in the code. #91's `trace(&KitShape)` needed the horizon T2a had yet to put in the Kit Shape, and its "`Mode` is an enum" was already true.

Check each criterion against the synthetic fixture encodings it relies on (`crates/mm-testkit/fixtures/pack/encodings/`). An encoding's limits and costs decide which `Illegal` reason a plan meets first. For example, a once-per-turn smite never reaches the spend cap. This check caught unreachable criteria in #24 and #27.

A criterion that checks against a figure in a research note names the fixture the note measured: read the note's section for it. #93 named `crusader-5.ron` for research 13 §6's figures, which were measured on `crusader-5-sideblade.ron`.
