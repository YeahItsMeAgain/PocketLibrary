# Domain Docs

How the engineering skills should consume this repo's domain documentation.

## Before exploring, read these

- [`GLOSSARY.md`](../../GLOSSARY.md) at the repo root: the domain language. This
  is a single-context repo, so there is one glossary and no `GLOSSARY-MAP.md`.
- [`docs/adr/`](../adr/): read the decisions that touch the area you are about to
  work in, and do not re-litigate one without saying so.

If either is missing, proceed silently. The `/domain-modeling` skill creates them
lazily when a term or decision gets resolved. Do not propose them upfront.

## File structure

```
/
├── GLOSSARY.md      ← Library, Book, Shelf, Placement, Cover, Spine, …
├── docs/adr/        ← one decision per file, numbered
└── src/
```

## Use the glossary's vocabulary

Use the glossary term when your output names a domain concept. This applies to
issue titles, refactor proposals, hypotheses, and test names. Use the term as
`GLOSSARY.md` defines it, including its `_Avoid_` list. Do not drift to the
synonyms the glossary rules out.

If the concept you need is not in the glossary, treat that as a signal. You are
either inventing language the project does not use, or you have found a real gap
worth raising with `/domain-modeling`.

## Flag ADR conflicts

If a proposal contradicts an ADR, surface it explicitly rather than silently
overriding it:

> _Contradicts ADR-0005 (on-device spine engine), but worth reopening because…_
