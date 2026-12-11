# 09: Device pass (owner phone)

**What to build:** The on-device proof only the owner's phone can give, per the device checklist: fresh install → Assets page lists both packs with exact sizes → start on Wi-Fi → Home/background (download continues, notification progresses, Pause works) → complete → pair narration, Follow works; skip downloads → Cloth shelf paints, spine queue waits across relaunch → download spine only → queued spines generate without relaunch; align works with spine pack absent; metered/Wi-Fi-off → "Waiting for Wi-Fi" + sized override; kill mid-download → relaunch resumes; upgrade over a pack-installed build → no Assets page, no re-download, both features work.

**Blocked by:** 08

**Status:** ready-for-human

- [ ] Fresh-install and skip paths behave as spec'd; background completion lands without relaunch tricks
- [ ] Metered, kill-resume, and failure/retry paths behave as spec'd
- [ ] Upgrade-survival acceptance passes (installed packs untouched across APK upgrade)
- [ ] Any failure is filed back against its owning ticket (01–08) with logs
