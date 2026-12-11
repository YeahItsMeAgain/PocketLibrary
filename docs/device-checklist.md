# Device checklist

Run these on a real phone against the signed release, not a debug build. This is
the release's definition of done: Playwright runs against the browser mock, so
storage, sharing and reader gestures are only covered here.

- [ ] Fresh install, then install the next release over it without uninstalling;
      the library folder grant, shelves, labels and progress survive.
- [ ] Choose a real folder, scan it, and confirm EPUB and PDF covers/metadata.
- [ ] Read an EPUB: page turns, swipe/tap, Contents, bookmark, position resume,
      highlight and note with a finger.
- [ ] Read a PDF: fit-width, pinch zoom, page jump, outline and position resume.
- [ ] Search Libgen, download a book, cancel/retry a slow download, confirm it
      lands on the lowest shelf with room.
- [ ] Export a backup to Downloads, import it, and confirm matched/new counts;
      try the explicit replace path on a throwaway library.
- [ ] Open a book in another app, return, and confirm it is marked reading.
- [ ] In Settings → Help & diagnostics, tap **Send diagnostics** and confirm the
      Android share sheet offers the zip to email/WhatsApp/Drive; if the WebView
      refuses file sharing, confirm the SAF save picker still writes it. Check
      `Copy summary` and `Clear logs`.
- [ ] Settings → Updates: check, read the notes, download, allow installs, and
      install over the previous build without losing data. Cancel the installer
      once and retry.
- [ ] Check Android back unwinds sheets, then the reader, then the app.
- [ ] Rotate the phone to landscape and confirm the shelf stays portrait.
- [ ] Scroll a large library, drag a book, filter by label and status, and record
      the first-paint and memory numbers on this phone for `docs/perf-shelf-benchmark.md`
      (its numbers are a Chromium proxy; the device run is still outstanding).
- [ ] Listen to an Audiobook: press **Listen** in its Flip, then pause and resume;
      both should answer immediately. Turn the screen off, background the app and
      leave it playing for ten minutes. Emulators lie about background audio, so
      this needs the phone.
- [ ] In the Listen view, scrub to another chapter and skip ±30 s; the elapsed
      and remaining clocks follow. Leave the room and confirm the mini-bar
      returns over the Flip and the shelf, and over the reader without covering
      a line of text.
- [ ] Play for a minute, swipe PocketLibrary away from Recents, reopen it, and
      resume: it should continue within a few seconds of the moment it stopped,
      not from the start. Repeat after scrubbing immediately before the kill.
- [ ] Let a chapter book reach its end while listening, then while the screen is
      off: the Book turns Finished and wears the gold ribbon on the shelf after
      the app returns; Listen again starts it over.
- [ ] With the screen locked, confirm the media notification and lock screen show
      the cover, title and author, and that play/pause and the ±30 s skip
      buttons work from both surfaces.
- [ ] Start another audio app while listening and confirm PocketLibrary pauses on
      the focus loss, then resumes when focus comes back.
- [ ] Force-stop PocketLibrary and confirm playback stops. Play again, then delete
      the Audiobook from its Flip and confirm playback stops before the row goes.
- [ ] Battery, half an hour: play with the screen off at the default volume and
      record the starting and ending charge on this phone.
- [ ] Start alignment on a Book whose narration is not yet aligned, turn the
      screen off and leave it for ten minutes, then return: the `Aligning …`
      notification is still there and the window clock advanced by roughly the
      time you were away. This is the check the foreground service exists for.
- [ ] While alignment runs, swipe PocketLibrary away from Recents, wait a
      minute, and reopen it: alignment continued (the window moved), the
      notification never vanished, and the app has a page rather than a blank
      window.
- [ ] Press **Stop** on the alignment notification from the shade: the
      notification goes, the chip says paused, and **Resume** continues the same
      window instead of starting the chapter again. Press it once more while the
      phone is in Doze.
- [ ] Let an unplugged phone fall below 15% during alignment: the queue pauses,
      the notification goes, diagnostics record `align.battery_paused`, and
      Resuming on a cable continues from the same window. Then force-stop
      PocketLibrary mid-window, reopen, and confirm the pending window resumes
      and no second notification is left behind.
- [ ] On a hot phone, record the temperature and time for one ten-minute
      alignment window; the ADR only promises the platform's limits, not
      thermal handling.
- [ ] With playback paused from the media notification and the app backgrounded,
      start an alignment pass (for example by pairing a Book while playback is
      paused) and confirm whether the alignment notification appears; if Android
      refuses the background start, the log says `align.service_refused` and the
      queue must still resume at the next launch.

## Model packs (ADR 0016)

- [ ] Fresh install: with a ready library, the Assets page appears on first
      launch and lists the missing packs (spine art models, narration
      alignment model, dictionary — about 123.2 MB in total) by plain name
      with their exact sizes under one overall loading bar; on Wi-Fi all
      downloads start by themselves (no button, no way past the page), and
      on metered data nothing starts until the sized tap. Pair a narration
      before the packs land and confirm Follow stays honestly off; generate
      a spine before the spine pack lands and confirm it queues rather than
      failing.
- [ ] Background completion and Pause: on Wi-Fi, start the pack downloads,
      then Home/background the app (and lock the screen for a while): the
      download continues, the notification progresses, and the Assets page and
      Settings show live progress on return. Press **Pause** in the
      notification, confirm the download stops and partial bytes are kept,
      resume it, let it complete in the background, and confirm completion
      lands (Settings/Assets show all packs installed) with no relaunch —
      then pair a narration and confirm Follow works.
- [ ] Metered waiting and sized override: on a metered connection (or with
      Wi-Fi off), try to start a pack download and confirm it waits as
      "Waiting for Wi-Fi" and spends no mobile data without a tap; read the
      exact megabytes on the override button, tap it, and confirm that one
      download proceeds on mobile data. Then start a download on Wi-Fi, switch
      to metered mid-download, and confirm it pauses to "Waiting for Wi-Fi"
      and resumes by itself back on an unmetered network.
- [ ] Kill mid-download: swipe PocketLibrary away from Recents (or kill it)
      halfway through a pack download, reopen it, and confirm the download
      resumes from where it stopped — progress continues from the partial
      bytes, not from zero — and completes.
- [ ] Mandatory game-style first launch: on a fresh install the Assets page
      appears with an overall loading bar and all downloads auto-start on
      Wi-Fi with no tap and no way past the page (there is no Continue/skip
      button); read the exact total megabytes (~123.2 MB including the
      dictionary), background the app, and confirm the notification
      progress continues. On metered data nothing auto-starts — confirm the
      sized tap is required instead.
- [ ] Offline dictionary after the gate: the library stays behind the
      Assets page until every pack — dictionary included — has landed, so
      there is no word lookup before the downloads; once the gate opens,
      turn on airplane mode, open a book, select a word and confirm its
      offline definition appears with no connection. Look up a word the
      offline dictionary misses, confirm the online fallback is reported
      honestly while offline, then reconnect, look it up again, go offline
      and confirm the cached definition now answers offline (the installed
      dictionary DB is writable by design).
- [ ] No spine generation until every download finishes: let the spine
      pack land (align starts next), press **Pause** on the Assets page
      during align's download, and confirm *no* spines start generating
      while align is paused or still downloading (the queue waits behind
      the gate, and no "preparing spines" chip shows over the page).
      Resume; when align lands, the gate opens and the queued spines
      generate *without relaunching the app* — this is the check that
      must not need a restart trick.
- [ ] Align independent of spine status: with the align pack downloaded
      (spine paused or still queued), pair a narration after the gate opens
      and confirm alignment runs and Follow works; alignment must not
      depend on a spine status call or on the spine pack having arrived
      first.
- [ ] Upgrade survival: with all packs installed and working, install the
      next release over it without uninstalling (airplane mode on if you want
      the no-network half proven) and confirm there is no Assets page, no
      pack re-download, spine generation and Follow work immediately, and
      offline word lookup still answers; packs survive the upgrade
      untouched, exactly as the library grant, shelves, labels and progress
      do.
