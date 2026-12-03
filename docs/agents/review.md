# Review rounds

Read when you run a review round: the first one after the implementer's own checks, and each one after a fix commit.

A round runs two project agents, `standards-reviewer` and `spec-reviewer` (`.claude/agents/`). Their prompts, reading lists, tools and model are fixed there. When the `/code-review` skill runs, spawn these two agent types in place of the sub-agents it would brief. They already carry the standards, the smell baseline and the report format, so don't paste any of these in.

The loop ends on a clean round: one that reviewed the latest commit and found no breaches and no gaps.

Before each round, re-read every amendment the ticket has against the diff as it now stands, and edit any the fix commit made untrue (before merge, edit the comment in place, as [`issue-tracker.md`](issue-tracker.md#corrections) shows). #21's amendments missed its fixes, and #93's still described a check its round-1 fix had replaced. Then run `cargo xtask stale --issues` on the wording each fix commit removed or narrowed, as CLAUDE.md's "Before review" does for the first round: #99's round-1 fix took a claim out of a module doc and left it in a function doc, which cost a round.

## The input block

Give each agent this block and nothing else.

```
Diff: main...HEAD            (scoped round: <sha>^..<sha>)
Ticket: #<n>
Round: full | scoped
Settled:                     (from round 2 on)
- <finding, one line> — fixed in <sha>
- <smell, one line> — deferred in the PR body
Context: <optional>
```

- **Settled lists findings, not a narrative.** A story of earlier rounds steers the reviewer toward more findings of the same kind.
- **Context adds no standard.** Anything the orchestrator wants the reviewer to know goes there, and each agent treats it as information. From retro-18's round 3, prompts that said "try to break it" turned each new edge case into a breach.

## A spec on an integration branch

When `/implement-spec` builds a spec's tickets on one branch, each ticket's commits are a range, `<previous ticket's tip>..<its tip>`, starting from `main`. A full round runs one `spec-reviewer` per ticket, on its range with `Ticket: #<ticket>`, and one `standards-reviewer` on `main...<integration branch>` with `Ticket: #<spec>`. Fix commits after it are sized as below, with `Ticket: #<spec>`, and the token table gives one spec cell per ticket (#143).

Each implementer posts its own ticket's amendments and heads-ups, as [`issue-tracker.md`](issue-tracker.md) shows, before the commit that links them, and reports their URLs. #151's implementers drafted theirs for the orchestrator to post, and each ticket then needed a commit to relink its in-repo amendments.

## Round sizes

Size each round by what the fix commit changed. A commit that does several of these gets the largest size among them.

- **Full round, both agents, on `main...HEAD`:** the commit changes behaviour, an assertion, a test's inputs, a public signature, or the text of an ADR amendment. An unreviewed ADR amendment is how 8ce624c merged in #16.
- **Scoped round, `standards-reviewer` only, on that commit's diff, with `model: "sonnet"`:** a rename, a refactor that changes no behaviour, a new test row a round asked for, or text in comments, docs or manifests. These can break a standard but can't open a spec gap, so a full round would only re-read unchanged code (#18 round 4, #56 round 2, #58 round 4).
- **No round:** the commit only corrects comments or docs a clean round flagged. The clean round already said what the text should be.

The first round on a ticket is always full, since there is no fix commit yet to size it by.

## Models

Full rounds run both agents on the session's model (`model: inherit`), because they judge behaviour against the standards and the ticket. Scoped rounds pass `model: "sonnet"` to `standards-reviewer`, because they check text and structure against written rules in one small diff, which doesn't need the larger model.

## Review rules

- **Old gaps are notes.** Each agent's "Classifying a finding" holds the rule. The ticket's scope is its diff; retro-20's round 4 spent a round fixing an old gap.
- **Smells are raised once.** The implementer fixes each in the next fix commit or defers it in the PR body, and it goes in the next round's Settled list. Smells alone never call for a round. #13 and #21 peeled smells one layer per round.
- **Disputing a hard finding.** The implementer doesn't dismiss a breach or gap they disagree with. They put it to the owner with a recommendation. #13 dismissed two findings, round 1 raised them again, and the owner had to rule.
- **Record tokens.** The orchestrator copies each agent's `total_tokens` from its task notification into the PR body, as below. Spec #61 measures its outcomes from these figures. A resumed agent's figure is the sum of its notifications, written `≥` when one reported none: #150's round 3 reviewers stopped at a usage limit, and the first notification carried no usage.

```
| Round | Commit | Size | Standards tokens | Spec tokens | Result |
|---|---|---|---|---|---|
| 1 | abc1234 | full | 41k | 38k | 2 breaches, 1 gap |
| 2 | def5678 | scoped | 12k | — | clean |
```

- **No rust-skills in review.** The agents have no Skill tool. Reviewers raised only general smells, which the baseline covers, and `m15-anti-pattern`'s idioms are mostly clippy pedantic's. The implementer runs `m15` once per ticket, before the first round (#64).
