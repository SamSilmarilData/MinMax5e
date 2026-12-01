# Writing tickets

Read when you write a ticket, or before you mark one `ready-for-agent`.

## The body

- **The body starts with a `## Current criteria` block:** the acceptance criteria as they now stand, as a checklist. It is the criteria's one home, so the body has no separate Acceptance criteria section. When an amendment changes a criterion, the block is edited in place and the change dated and linked, as [`issue-tracker.md`](issue-tracker.md#current-criteria) shows. #27's body was effectively replaced by eight heads-up comments its implementer had to reconcile.
- **Each criterion names the fixture or encoding it relies on,** by its path under `crates/mm-testkit/fixtures/` or its Content ID. A criterion that names none can't be checked before work starts.
- **A criterion that asks for a link means a Markdown link with the full URL.** GitHub renders a bare `#n` as a link in issues and PRs, but not in a tracked file: #104's §12 rows said `(#104)`, a spec gap.
- A parent spec's body has a `## Gates` checklist instead, as `issue-tracker.md` shows.

## Before `ready-for-agent`

Check a criterion that names a signature or a type against `main` and the spec's Gate order: each input it needs exists by the ticket's turn, or the criterion names the earlier ticket that adds it, and a smell it fixes is still in the code. #91's `trace(&KitShape)` needed the horizon T2a had yet to put in the Kit Shape, and its "`Mode` is an enum" was already true.

Check each criterion against the synthetic fixture encodings it relies on (`crates/mm-testkit/fixtures/pack/encodings/`). An encoding's limits and costs decide which `Illegal` reason a plan meets first. For example, a once-per-turn smite never reaches the spend cap. This check caught unreachable criteria in #24 and #27.

A criterion that claims two computations agree bit for bit states why they do the same float operations in the same order, or the ticket probes that first. Floating-point sums regrouped in another order differ in the last bits. #95's criterion 4 promised bit-identical goldens on a reduced Tape whose merged nodes regroup the Pmf sums, so bit equality was impossible by construction. A probe after the forward pass found it, and it cost an owner decision mid-ticket ([amendment](https://github.com/SamSilmarilData/MinMax5e/issues/95#issuecomment-7278960019)).

A criterion about a Claude Code hook or setting states the behaviour (which calls must trigger it) and leaves the mechanism to the implementer, who probes it live. #120's named an `if` rule's command, and a probe found the rule blind to heredoc bodies, #95's own case.

A criterion that checks against a figure in a research note names the fixture the note measured: read the note's section for it. #93 named `crusader-5.ron` for research 13 §6's figures, which were measured on `crusader-5-sideblade.ron`.
