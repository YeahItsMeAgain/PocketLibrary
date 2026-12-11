# 08: Integration verification

**What to build:** The whole spec proven together on the integration branch: full gate green, a release Android build whose APK is asserted to be the small base (no model assets, no duplicate runtime asset, pinned native runtime intact, stripped libc++), and release checks passing against the new staging/publishing flow. Context: spec.md Testing Decisions.

**Blocked by:** 01, 02, 03, 04, 05, 06, 07

**Status:** ready-for-agent

- [ ] `./scripts/check.sh` (full where the gate supports it) passes on the integration branch, allowing only the recorded pre-existing baseline failure (`spine_width::tests::widths_match_the_typescript_spine_style`, see spec Further Notes)
- [ ] Android build succeeds; APK assertions confirm ~35 MB-class base with no `assets/` model entries and the runtime pin intact
- [ ] Release-check passes; known failures, if any, are named with their owning ticket rather than papered over
