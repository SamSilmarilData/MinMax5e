# Domain Docs

Read before you name a domain concept (in an issue title, a proposal, a test name, a public item), or work in an area an ADR decides.

This repo has one context:

- **`GLOSSARY.md`** at the repo root.
- **`docs/adr/`**: read the ADRs that touch the area you work in, and only those. Find them through the ADR index, [`docs/adr/README.md`](../adr/README.md).

## Use the glossary's vocabulary

When your output names a domain concept, use the term as `GLOSSARY.md` defines it, and not a synonym its _Avoid_ lists name. A term the glossary lacks may still be defined in an ADR or a research note: run `git grep -i '<term>' docs` before you define it. #104 defined its own prune ratio beside ADR-0057's. A concept the glossary lacks means either you are inventing language the project doesn't use (reconsider), or there is a real gap (note it for `/domain-modeling`).

## Flag ADR conflicts

If your output contradicts an ADR, say so explicitly rather than override it silently:

> _Contradicts ADR-0007 (event-sourced orders), but worth reopening because…_

A change to the decision itself follows CLAUDE.md's "Before revisiting a decision".
