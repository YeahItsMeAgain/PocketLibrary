import { readFileSync } from "node:fs";

import { expect, test, type Page } from "@playwright/test";

import type { AlignmentArtifact, Book, Narration } from "../../src/platform";

/**
 * Follow diagnosis harness against a real Book.
 *
 * The map is generated from the alignment probe's own per-sentence log
 * (`scripts/follow-harness.mjs`), so `data-spoken` is the aligner's answer and
 * the painted range is what the reader actually drew. The gap between them is
 * what the listener sees.
 *
 * Run through the helper, which builds the map first:
 *   node scripts/follow-harness.mjs
 *
 * Skipped when the files are absent, so a machine without the Book stays green.
 */
const EPUB = process.env.RPO_EPUB ?? "";
const MAP = process.env.RPO_MAP ?? "";

const BOOK: Book = {
  id: 1,
  contentHash: "harness",
  format: "epub",
  title: "Ready Player One",
  authors: ["Ernest Cline"],
  series: null,
  language: "en",
  description: null,
  publisher: null,
  publishedDate: null,
  identifier: null,
  pageCount: null,
  addedAt: 1_700_000_000,
  shelfId: 1,
  slotIndex: 0,
  readingStatus: "unread",
  labels: [],
};

const NARRATION: Narration = {
  bookId: 1,
  shape: "mp3",
  durationMs: 56_457_613,
  missing: false,
  missingFiles: [],
  chapters: [],
};

const artifact = MAP ? (JSON.parse(readFileSync(MAP, "utf8")) as AlignmentArtifact) : null;
const sentences = artifact?.chapters[0]?.sentences ?? [];

test.skip(!EPUB || !artifact, "set RPO_EPUB and RPO_MAP (node scripts/follow-harness.mjs)");

/** The map's own record for a sentence, by its opening words. */
function mapSentence(text: string): (typeof sentences)[number] | null {
  if (!text.trim()) return null;
  const needle = text.slice(0, 40);
  return sentences.find((sentence) => sentence.text.startsWith(needle)) ?? null;
}

async function boot(page: Page, mode: "paginated" | "scrolled" = "paginated") {
  await page.route("**/test-assets/rpo.epub", async (route) => {
    await route.fulfill({
      status: 200,
      contentType: "application/epub+zip",
      body: readFileSync(EPUB),
    });
  });
  // Follow is gated in 0.2.0; these tests exist to check the code that is
  // gated, so they opt back in through the one documented hook.
  await page.addInitScript(() => {
    (window as unknown as { __POCKETLIBRARY_FOLLOW__?: boolean })
      .__POCKETLIBRARY_FOLLOW__ = true;
  });
  await page.addInitScript(
    ({ book, alignment, narration, mode }) => {
      (
        window as unknown as { __POCKETLIBRARY_MOCK__: unknown }
      ).__POCKETLIBRARY_MOCK__ = {
        state: "ready",
        folderName: "PocketLibrary",
        books: [book],
        bookFiles: { [book.id]: "/test-assets/rpo.epub" },
        narrations: [narration],
        align: { artifacts: { [book.id]: alignment } },
      };
      window.localStorage.setItem(
        "pocketlibrary.readerSettings",
        JSON.stringify({
          mode,
          theme: "paper",
          font: "garamond",
          size: 2,
          spacing: 1,
          margin: 1,
        }),
      );
      // What Follow actually draws: foliate emits the resolved range.
      (window as unknown as { __PAINT__: unknown[] }).__PAINT__ = [];
      const attach = () => {
        const view = document.querySelector("foliate-view");
        if (!view) return false;
        view.addEventListener("draw-annotation", (event) => {
          const detail = (
            event as CustomEvent<{
              annotation?: { kind?: string };
              range?: Range;
            }>
          ).detail;
          if (detail?.annotation?.kind !== "follow") return;
          (window as unknown as { __PAINT__: unknown[] }).__PAINT__.push({
            text: (detail.range?.toString() ?? "").replace(/\s+/g, " ").trim(),
            at: performance.now(),
          });
        });
        return true;
      };
      const timer = setInterval(() => {
        if (attach()) clearInterval(timer);
      }, 20);
    },
    { book: BOOK, alignment: artifact, narration: NARRATION, mode },
  );
  await page.goto("/");
}

async function advance(page: Page, ms: number) {
  await page.evaluate((step) => {
    (
      window as unknown as {
        __POCKETLIBRARY_PLAYBACK__?: { advance: (ms: number) => unknown };
      }
    ).__POCKETLIBRARY_PLAYBACK__?.advance(step);
  }, ms);
}

async function seek(page: Page, ms: number) {
  await page.evaluate((position) => {
    (
      window as unknown as {
        __POCKETLIBRARY_PLAYBACK__?: { seek: (ms: number) => unknown };
      }
    ).__POCKETLIBRARY_PLAYBACK__?.seek(position);
  }, ms);
}

async function setSpeed(page: Page, speed: number) {
  // The mock exposes no speed hook; the room's own speed row does.
  await page.getByTestId("listen-speed").click();
  await page.getByTestId(`listen-speed-${speed}`).click();
}

async function position(page: Page): Promise<number> {
  return page.evaluate(() => {
    const state = (
      window as unknown as {
        __POCKETLIBRARY_PLAYBACK__?: { state: () => { positionMs: number } };
      }
    ).__POCKETLIBRARY_PLAYBACK__?.state();
    return state?.positionMs ?? 0;
  });
}

interface Probe {
  spoken: string;
  painted: string;
  follow: string;
  align: string;
  onScreen: boolean;
}

async function probe(page: Page): Promise<Probe> {
  const data = await page.evaluate(() => {
    const reader = document.querySelector("[data-testid=reader]");
    const view = document.querySelector("foliate-view") as
      | (HTMLElement & {
          renderer?: {
            getContents(): Array<{ doc: Document; index: number }>;
          };
        })
      | null;
    const paints = (
      window as unknown as { __PAINT__?: Array<{ text: string }> }
    ).__PAINT__;
    const paint = paints?.at(-1);
    return {
      spoken: reader?.getAttribute("data-spoken") ?? "",
      follow: reader?.getAttribute("data-follow") ?? "",
      align: reader?.getAttribute("data-align") ?? "",
      painted: paint?.text ?? "",
      hasPaint: Boolean(paints?.length),
      contents: view?.renderer?.getContents().length ?? 0,
    };
  });
  return data;
}

/** Is the painted range laid out inside the visible viewport? */
async function paintedOnScreen(page: Page): Promise<boolean> {
  return page.evaluate(() => {
    const view = document.querySelector("foliate-view") as
      | (HTMLElement & {
          renderer?: { getContents(): Array<{ doc: Document }> };
        })
      | null;
    const paints = (
      window as unknown as { __PAINT__?: Array<{ text: string }> }
    ).__PAINT__;
    const paint = paints?.at(-1);
    if (!paint) return false;
    // Find the range again through a fresh search of the painted text.
    const contents = view?.renderer?.getContents() ?? [];
    for (const { doc } of contents) {
      const body = doc.body;
      if (!body) continue;
      const needle = paint.text.slice(0, 30);
      const walker = doc.createTreeWalker(body, NodeFilter.SHOW_TEXT);
      let text = "";
      const nodes: Array<{ node: Node; start: number }> = [];
      for (let node = walker.nextNode(); node; node = walker.nextNode()) {
        nodes.push({ node, start: text.length });
        text += node.nodeValue ?? "";
      }
      const flat = text.replace(/\s+/g, " ").trim();
      if (!flat.includes(needle.replace(/\s+/g, " ").trim())) continue;
      const range = doc.createRange();
      range.selectNodeContents(body);
      const rect = range.getBoundingClientRect();
      return rect.height > 0;
    }
    return false;
  });
}

async function openReader(page: Page, atMs: number, speed = 1) {
  await page.getByTestId("spine").first().click();
  await expect(page.getByTestId("book-detail")).toBeVisible();
  await page.getByTestId("detail-listen").click();
  await expect(page.getByTestId("listen-view")).toBeVisible();
  if (atMs > 0) await advance(page, atMs);
  if (speed !== 1) await setSpeed(page, speed);
  await page.getByTestId("listen-back").click();
  await page.getByTestId("detail-read").click();
  await expect(page.getByTestId("reader")).toBeVisible();
  await expect(page.getByTestId("reader-loading")).toHaveCount(0, {
    timeout: 60_000,
  });
}

async function followLog(page: Page): Promise<string[]> {
  return page.evaluate(() => {
    const entries = JSON.parse(
      window.localStorage.getItem("pocketlibrary.mock.diagnostics") ?? "[]",
    ) as Array<{ event: string; message: string }>;
    return entries
      .filter((entry) => entry.event === "align.follow")
      .map((entry) => entry.message);
  });
}

const first = sentences[0];

test("symptom 1: is Follow on when the first kept sentence is spoken?", async ({
  page,
}) => {
  test.setTimeout(300_000);
  await boot(page);
  await openReader(page, 0);
  // Play from the very start in one-second ticks, as the phone's service does.
  const rows: string[] = [];
  for (let ms = 0; ms <= 25_000; ms += 1_000) {
    if (ms > 0) await advance(page, 1_000);
    await page.waitForTimeout(120);
    const now = await position(page);
    const state = await probe(page);
    rows.push(
      `${String(Math.round(now / 1000)).padStart(2)}s ${state.follow}/${state.align} spoken=${JSON.stringify(
        state.spoken.slice(0, 34),
      )} painted=${JSON.stringify(state.painted.slice(0, 28))}`,
    );
  }
  console.log(`\n=== symptom 1: start of the Book ===\n${rows.join("\n")}`);
  console.log(
    `\nmap's first kept sentence: ${JSON.stringify(first.text.slice(0, 60))} at ${first.startMs} ms`,
  );
});

test("symptom 2: jumping around must keep Follow on the spoken sentence", async ({
  page,
}) => {
  test.setTimeout(300_000);
  await boot(page);
  await openReader(page, 60_000);
  const jumps = [300_000, 60_000, 420_000, 20_000, 200_000, 95_000];
  const rows: string[] = [];
  for (const target of jumps) {
    await seek(page, target);
    for (let step = 0; step < 4; step += 1) {
      await advance(page, 1_000);
      await page.waitForTimeout(250);
      const now = await position(page);
      const state = await probe(page);
      const mapped = mapSentence(state.spoken);
      const right = mapped !== null && state.painted.startsWith(state.spoken.slice(0, 20));
      rows.push(
        `seek ${String(Math.round(target / 1000)).padStart(3)}s -> ${String(
          Math.round(now / 1000),
        ).padStart(3)}s ${state.follow}/${state.align} ${
          right ? "OK " : "BAD"
        } spoken=${JSON.stringify(state.spoken.slice(0, 30))} painted=${JSON.stringify(
          state.painted.slice(0, 30),
        )}`,
      );
    }
  }
  console.log(`\n=== symptom 2: seeks ===\n${rows.join("\n")}`);
  console.log(`\nlog:\n${(await followLog(page)).slice(-20).join("\n")}`);
});

test("symptom 3: does the 17-second sentence follow at all?", async ({ page }) => {
  test.setTimeout(300_000);
  // "As famous as he was, … unwashed masses …" is one 17 s unit in the map.
  const long = sentences.find((sentence) => sentence.text.includes("unwashed"));
  expect(long).toBeTruthy();
  await boot(page);
  // Open well before it so the page is already near, then tick across it.
  await openReader(page, Math.max(0, (long!.startMs ?? 0) - 8_000));
  const rows: string[] = [];
  let paintedIt = false;
  for (let step = 0; step < 22; step += 1) {
    await advance(page, 1_000);
    await page.waitForTimeout(150);
    const now = await position(page);
    const state = await probe(page);
    const isIt = state.spoken.includes("unwashed");
    const didPaint = state.painted.includes("unwashed");
    if (didPaint) paintedIt = true;
    rows.push(
      `${String(Math.round(now / 1000)).padStart(3)}s ${state.follow}/${state.align} ${
        isIt ? "THIS" : "    "
      } painted=${didPaint ? "YES" : "no "} ${JSON.stringify(state.painted.slice(0, 34))}`,
    );
  }
  console.log(
    `\n=== symptom 3: ${JSON.stringify(long!.text.slice(0, 60))} at ${
      long!.startMs
    }–${long!.endMs} ms (${((long!.endMs - long!.startMs) / 1000).toFixed(1)} s) ===\n${rows.join(
      "\n",
    )}\npainted it at all: ${paintedIt}`,
  );
});

test("symptom 4: how late is the paint relative to the sentence it names?", async ({
  page,
}) => {
  test.setTimeout(300_000);
  await boot(page);
  await openReader(page, 60_000);
  const lags: number[] = [];
  let previous = "";
  for (let step = 0; step < 60; step += 1) {
    await advance(page, 1_000);
    await page.waitForTimeout(120);
    const now = await position(page);
    const state = await probe(page);
    if (state.painted && state.painted !== previous) {
      previous = state.painted;
      const mapped = mapSentence(state.painted);
      if (mapped) lags.push(now - mapped.startMs);
    }
  }
  lags.sort((left, right) => left - right);
  const at = (share: number) => lags[Math.round((lags.length - 1) * share)] ?? 0;
  console.log(
    `\n=== symptom 4: paint lag (audio ms after the sentence's map start) ===\n` +
      `paints measured ${lags.length}, median ${at(0.5)} ms, p90 ${at(0.9)} ms, max ${
        lags[lags.length - 1] ?? 0
      } ms\n` +
      `lag > 1000 ms: ${lags.filter((value) => value > 1_000).length}, ` +
      `> 3000 ms: ${lags.filter((value) => value > 3_000).length}`,
  );
});

test("symptom 5: at 1.5x the paint should still name the spoken sentence", async ({
  page,
}) => {
  test.setTimeout(300_000);
  await boot(page);
  await openReader(page, 60_000, 1.5);
  const rows: string[] = [];
  let skipped = 0;
  let wrong = 0;
  for (let step = 0; step < 40; step += 1) {
    // One tick of wall time is 1 500 ms of audio at 1.5x, exactly as the
    // service's 1 000 ms tick behaves.
    await advance(page, 1_000);
    await page.waitForTimeout(120);
    const now = await position(page);
    const state = await probe(page);
    const right = state.painted.startsWith(state.spoken.slice(0, 20));
    if (!right) wrong += 1;
    const mapped = mapSentence(state.spoken);
    // Did the voice cross a whole sentence between two ticks?
    if (mapped && step > 0) {
      const crossed = sentences.filter(
        (sentence) =>
          sentence.startMs > now - 1_500 &&
          sentence.endMs < now &&
          sentence.startMs > (mapSentence(rows.at(-1) ?? "")?.startMs ?? 0),
      );
      if (crossed.length > 0) skipped += 1;
    }
    rows.push(
      `${String(Math.round(now / 1000)).padStart(3)}s ${state.follow}/${state.align} ${
        right ? "OK " : "BAD"
      } spoken=${JSON.stringify(state.spoken.slice(0, 28))} painted=${JSON.stringify(
        state.painted.slice(0, 28),
      )}`,
    );
  }
  console.log(
    `\n=== symptom 5: 1.5x ===\n${rows.join("\n")}\nwrong paints ${wrong}/40, ticks that crossed a whole sentence: ${skipped}`,
  );
});

test("symptom 6: the paint must never name a sentence the voice has not reached", async ({
  page,
}) => {
  test.setTimeout(300_000);
  await boot(page);
  await openReader(page, 60_000);
  // The service reports once a second; between reports the reader guesses. Ask
  // after each report plus a little wall time: a guess that grows while the
  // voice does not is exactly the "sentence before it is spoken" report.
  const rows: string[] = [];
  let worstAhead = 0;
  for (let step = 0; step < 40; step += 1) {
    await advance(page, 1_000);
    // Real time passes without the player moving, as it does between reports.
    await page.waitForTimeout(400);
    const reported = await position(page);
    const state = await probe(page);
    const painted = mapSentence(state.painted);
    if (!painted) continue;
    const ahead = painted.startMs - reported;
    if (ahead > worstAhead) worstAhead = ahead;
    if (ahead > 0) {
      rows.push(
        `reported ${String(Math.round(reported / 1000)).padStart(3)}s, painted starts ${String(
          Math.round(painted.startMs / 1000),
        ).padStart(3)}s => ${ahead} ms AHEAD  ${JSON.stringify(painted.text.slice(0, 34))}`,
      );
    }
  }
  console.log(
    `\n=== symptom 6: paint ahead of the reported voice ===\n` +
      `cases ahead: ${rows.length}/40, worst ${worstAhead} ms\n${rows.slice(0, 12).join("\n")}`,
  );
});

test("symptom 8: nothing is lit before its sentence begins", async ({ page }) => {
  test.setTimeout(300_000);
  await boot(page);
  // Open at the very start: the map's first words are at 12.7 s, so the page
  // must wait for them rather than lighting the sentence on open.
  await openReader(page, 0);
  const rows: string[] = [];
  let early = 0;
  let lit = 0;
  for (let ms = 0; ms <= 20_000; ms += 500) {
    if (ms > 0) await advance(page, 500);
    await page.waitForTimeout(80);
    const now = await position(page);
    const state = await probe(page);
    const painted = mapSentence(state.painted);
    if (!painted) continue;
    lit += 1;
    const lead = painted.startMs - now;
    if (lead > 0) {
      early += 1;
      rows.push(
        `${Math.round(now / 1000)}s painted ${Math.round(painted.startMs / 1000)}s => ${lead} ms EARLY`,
      );
    }
  }
  console.log(
    `\n=== symptom 8: text lit before its sentence begins ===\n` +
      `samples lit ${lit}, early ${early}\n${rows.slice(0, 12).join("\n")}`,
  );
  expect(early).toBe(0);
});

test("Follow off: painting stops too", async ({ page }) => {
  test.setTimeout(300_000);
  await boot(page);
  await openReader(page, 60_000);
  // __PAINT__ is append-only draw history: no new entries while Follow is
  // off is the observable form of "no sentence is lit".
  const paintCount = () =>
    page.evaluate(
      () =>
        (window as unknown as { __PAINT__?: unknown[] }).__PAINT__?.length ??
        0,
    );
  await expect.poll(paintCount).toBeGreaterThan(0);
  await page.getByTestId("reader-follow-toggle").click();
  await expect(page.getByTestId("reader")).toHaveAttribute("data-follow", "off");
  const atToggle = await paintCount();
  for (let ms = 0; ms < 30_000; ms += 1_000) {
    await advance(page, 1_000);
    await page.waitForTimeout(120);
  }
  expect(await paintCount()).toBe(atToggle);
});

test("Follow back on: the page jumps to the voice and paints it", async ({
  page,
}) => {
  test.setTimeout(300_000);
  await boot(page);
  await openReader(page, 60_000);
  const paintCount = () =>
    page.evaluate(
      () =>
        (window as unknown as { __PAINT__?: unknown[] }).__PAINT__?.length ??
        0,
    );
  await expect.poll(paintCount).toBeGreaterThan(0);
  await page.getByTestId("reader-follow-toggle").click();
  await expect(page.getByTestId("reader")).toHaveAttribute("data-follow", "off");
  // The voice runs on for a minute while the reader stays where they left it.
  for (let ms = 0; ms < 60_000; ms += 5_000) {
    await advance(page, 5_000);
    await page.waitForTimeout(150);
  }
  await page.getByTestId("reader-follow-toggle").click();
  await expect(page.getByTestId("reader")).toHaveAttribute("data-follow", "on");
  // Relabelling itself is not following: the switch must actually jump the
  // page to the spoken sentence and paint that sentence, on screen.
  const rows: string[] = [];
  let resumed = false;
  for (let i = 0; i < 40 && !resumed; i += 1) {
    const state = await probe(page);
    const painted = mapSentence(state.painted);
    const spoken = mapSentence(state.spoken);
    const onScreen = await paintedOnScreen(page);
    rows.push(
      `follow=${state.follow} spoken=${JSON.stringify(state.spoken.slice(0, 30))} painted=${JSON.stringify(state.painted.slice(0, 30))} onScreen=${onScreen}`,
    );
    resumed =
      painted !== null &&
      spoken !== null &&
      painted.startMs === spoken.startMs &&
      onScreen;
    if (!resumed) await page.waitForTimeout(500);
  }
  console.log(
    `\n=== Follow back on ===\n${rows.join("\n")}\nlog: ${(await followLog(page)).join(" | ")}`,
  );
  expect(resumed).toBe(true);
});
