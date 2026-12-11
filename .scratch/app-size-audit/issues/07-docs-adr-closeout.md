# 07: Docs + ADR close-out

**What to build:** The paper trail for downloadable packs: a new ADR superseding the vendoring passages of the alignment ADR (immutable self-hosting on project releases instead of vendored/upstream copies, citing the Hugging Face incident), the spine-engine ADR's delivery note updated (downloader shipped as the backgroundable Assets page), build docs describing the new staging/publishing/APK assertions, and the device checklist gaining the pack scenarios (background completion, metered, kill-resume, upgrade survival, spine-without-relaunch). Glossary already defines *pack* (owner-confirmed during grilling).

**Blocked by:** 03, 06

**Status:** resolved

- [ ] New ADR records self-hosted immutable content-addressed packs + upgrade-survival storage rules; superseded vendoring passages marked superseded, not rewritten
- [ ] Spine ADR delivery note, build docs, and device checklist describe the shipped behavior; no doc claims the old staging/assertions
- [ ] `./scripts/check.sh` docs stage passes

## Comments

Integrator closure (07): Merged via a18395f. ADR 0016 added; 0009 superseded-in-part note; 0005 delivery note updated. NOTE: 0016 assumes dictionary ADR 0015 lands from its parallel branch.
