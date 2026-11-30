# 04: Gate and vocabulary

**What to build:** the shelf is dressed, and the project's own words and checks agree with it. Add the two new domain terms, remove the documentation and dead values left by the upright/flush stopgap, and prove the whole thing against the single gate.

**Blocked by:** 01, 02, 03.

**Status:** ready-for-agent

- [ ] The glossary defines **Lean** and **Wear** in the project's voice, each with the words to avoid, using the spec's rules (support, one per pair, foot-out, the wedge; deterministic, decorative, does not move a book).
- [ ] Every "upright and flush" / "always upright" explanation and the dead identity-lean value are gone, including stale comments in the binding style and the drag hook.
- [ ] No dead lean CSS or unused variables remain; the stylesheet default, the planner and the drag transform still agree on one source of truth.
- [ ] The current upright/flush regression test has been replaced, not left alongside the new one.
- [ ] The fast gate runs the rewritten shelf spec: the new e2e file is added to the gate's Playwright list rather than left out, so a green gate proves the lean rules.
- [ ] `./scripts/check.sh` passes.
- [ ] Each acceptance point in `.scratch/shelf-lean-wear/spec.md` is covered by a unit or e2e test, or is explicitly documented as visual-only.
