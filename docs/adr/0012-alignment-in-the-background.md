# Alignment keeps running with the screen off, and the queue is its only source

**Status: draft, not ratified.** Written on `feat/align-background` by an agent.
The project owner has not approved it, and the device pass below has not been
run.

Alignment is minutes of inference per window, and a ten-hour Book is hours of
it. Until now it only advanced while the activity was visible: the worker is a
plain Rust thread in `src-tauri/src/align_queue.rs`, nothing held the CPU, and
Android froze the process the moment the app went to the background. The person
watched the Flip show `Aligning your place · 0:06 of 10:00 · about 29m 43s left`,
left the app, came back, and saw the same clock. The queue file was already
crash-safe; what was missing was a reason for Android to let the process
compute.

**Chosen: a `specialUse` foreground service, started and driven from Rust.** The
shell spawns a supervisor thread the first time the worker takes a job
(`AlignQueue::begin_next`). It polls `AlignQueue` once a second, posts the words
the queue implies, re-arms the service every thirty seconds (an OEM freeze or a
system stop must not end alignment silently), and stops it when the queue
drains, pauses or is stopped. The Kotlin `AlignService` holds a notification, a
`PARTIAL_WAKE_LOCK` and its own lifetime, and nothing else: no Book, no window,
no queue. Every line about the work comes from Rust; the service only draws it.
A background start therefore never asks the WebView for `align_status`, and a
destroyed page cannot leave the shade describing work that has stopped. This is
the same shape as the download service in ADR 0010, and deliberately so; the
seam was already proven.

**`specialUse` is the honest type.** Alignment is computation. It is not a
transfer (`dataSync`, and that type also carries Android 15's six-hour daily
cap), not playback (`mediaPlayback`), not a camera, microphone or location use,
and not `mediaProcessing`, which is for producing media files. Android 14+
requires a type, so the manifest declares `specialUse` with the
`PROPERTY_SPECIAL_USE_FOREGROUND_SERVICE` justification, and the permission
`FOREGROUND_SERVICE_SPECIAL_USE`. Both the committed manifest and
`scripts/android-patches/apply.py` carry it, so a regenerated Android tree gets
the service back. `specialUse` has no daily cap on Android 15; `onTimeout` is
implemented anyway, pauses the queue and stops before the platform can throw out
of a running service, because the next version's allowance is not ours to
promise. **This app is distributed as an APK from a self-hosted server and
GitHub releases, not through Play.** Play's `specialUse` declaration and review
are therefore not a gate today; shipping on Play would require writing that
declaration and re-checking the policy, and this record should not be read as a
decision about Play.

**The notification says what is happening, and disappears when it stops.**
`Aligning The Dispossessed` with `Window 2 of 5 · about 29m 43s left`; a
chaptered Book says `Chapter 3 of 12`; a first run says
`Downloading the aligner · 43%` with real byte progress from the bundle
download. The count is the queue's position, not a promise about the Book, and
the bar for a window is the same conservative time estimate the Flip shows
(`ALIGN_WINDOW_WALL_RATE`), never a measured percentage: the aligner reports
phases, not frames. The Stop action is not a cancel. It calls `align_pause`,
which pauses the queue and returns the window in flight to the front of its own
rank, so Resume on the chip continues that window instead of aligning the whole
chapter again. This is a change to pause semantics, and it is the point: a
notification that vanished while the aligner kept burning battery behind it
would be a lie, and a pause that threw away a half-aligned ten-minute window
would be worse.

**Battery is part of the design, not an afterthought.** Before the supervisor
starts the service, and every thirty seconds while it runs, it asks the Kotlin
plugin for the charge and whether the phone is charging. Below 15%, unplugged,
it pauses the queue (the same pause the shade's Stop uses), removes the
notification, records `align.battery_paused` and lets the process go. A phone at
4% that finishes a Book has cost more than the Book is worth. It does **not**
resume automatically: the service that would run a monitor is exactly what just
stopped, and a background process without a foreground service may be frozen.
The next explicit Resume or enqueue checks the battery again, so a charging
phone continues and an unplugged one waits. Charging always wins, because the
alternative is nagging someone who is already on a cable. Thermal throttling is
not handled by this slice; the platform's own limits are the only bound, and the
device pass should record temperature and time per window on a hot phone.

**Swipe-away keeps it; a force stop does not, and the queue survives both.** The
service uses `stopWithTask="false"`, and `RunEvent::ExitRequested` is refused
while `align_foreground::active()` or a download is live, so a swipe out of
Recents leaves the process and its wake lock alone. The existing window repair
(tauri-apps/tauri#15671, ADR 0010) reattaches a page when the task comes back;
nothing about alignment depends on that page. A force stop, an LMK kill or a
battery pull releases the lock and takes the notification with the process
(`START_NOT_STICKY`: there is no page and no queue in the service, so a sticky
restart could only draw an empty notification). `queue.json` persists the
current item first and every completed chapter is already in the artifact, so
the next launch's `AlignQueue::kick` resumes the window that was in flight. The
one thing a kill loses is the seconds between the last completed chapter and
the kill, and that window is retried whole.

Rejected, and why. **Reusing `DownloadService`**: its `dataSync` type would
pretend this is a transfer, inherit the six-hour cap, and put alignment and a
download in one notification whose Pause and Cancel buttons mean different
things. Its state also comes from download rows; alignment would have to grow a
fake row. **`mediaProcessing`**: it is for transcoding or converting media, and
it carries the same six-hour cap. **WorkManager**: a background task is capped
at ten minutes per run and is deferred into Doze, which is the opposite of "keep
working for forty minutes"; the worker is also in-process Rust, so a job would
have to start a process that does not know how to run without Tauri's setup.
**Keeping the page awake**: Chromium throttles a backgrounded page's timers (the
download bar froze at 36% while 190 MB arrived) and a swipe destroys it
outright, so the page cannot be the owner. **A service-level power policy**:
the Kotlin service already knows nothing about alignment, and giving it a
battery threshold would split the decision across two languages.

What this still does not do. It does not keep aligning after a swipe if the
person then force-stops the app, and it does not resurrect alignment in a new
process without a launch. A `WorkManager` or `JobScheduler` wake-up that starts
a headless alignment process is the next slice if that turns out to matter;
today the queue is resumed by the next launch, exactly as a download is. The
paused flag is still process state, not `queue.json` state: a kill resumes the
queue rather than remembering a pause, which is why the battery guard re-reads
the charge before every start. The notification is a second ongoing
notification while an Audiobook plays, which is the cost of saying out loud
that the CPU is busy.

What only a device pass settles: whether a cold-start `startForegroundService`
from Rust is accepted on the phones people use (Android 12+ refuses background
starts; the launch and the play that usually precede alignment are foreground,
but pausing playback from the media notification is not one of those), whether
an OEM keeps the partial wake lock for hours or silently disables it (the
service re-takes it and reports `align.wake_lock_lost`), whether the
notification text fits the collapsed shade on a narrow screen, what the battery
and temperature actually do for thirty minutes of alignment, whether a swipe
mid-window still ends in a second window with the same job, and whether Android
16 changes the `specialUse` allowance. When the start is refused, the shell
records `align.service_refused` and stops re-arming; alignment still runs while
the process lives, and the queue is resumed at the next launch. The service's
type is the one piece that is a platform contract rather than a choice, and it
is the piece a device pass is least able to prove in advance.
