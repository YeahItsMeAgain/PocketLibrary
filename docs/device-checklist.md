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
