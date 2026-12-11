# 09: Device pass (owner phone)

**What to build:** The on-device proof only the owner's phone can give, per the device checklist: fresh install → mandatory Assets page auto-downloads both packs game-style under one overall loading bar (metered: sized tap instead) → Home/background (download continues, notification progresses, Pause works) → complete → pair narration, Follow works; spine pack landing generates queued spines without relaunch; align works without any spine status call; metered/Wi-Fi-off → "Waiting for Wi-Fi" + sized override; kill mid-download → relaunch resumes on the Assets page; upgrade over a pack-installed build → no Assets page, no re-download, both features work. (Amended by ticket 10: the original skip/continue scenario no longer exists.)

**Blocked by:** 08, 10

**Status:** ready-for-human

- [ ] Fresh-install mandatory auto-download behaves as spec'd; background completion lands without relaunch tricks
- [ ] Metered, kill-resume, and failure/retry paths behave as spec'd
- [ ] Upgrade-survival acceptance passes (installed packs untouched across APK upgrade)
- [ ] Any failure is filed back against its owning ticket (01–08, 10) with logs
