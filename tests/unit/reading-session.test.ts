/**
 * The reading session behind both Readers, tested through its interface.
 *
 * One scenario table runs against both format adapters, because the whole
 * point of the seam is that only the locator document differs. Time is a fake
 * clock: the session never reaches for window.setTimeout here.
 */
import assert from "node:assert/strict";
import { describe, test } from "node:test";

import type { Bookmark } from "../../src/platform/types.ts";
import {
  createReadingSession,
  type LocatorAdapter,
  type ReadingPosition,
  type ReadingSessionStore,
  type SessionClock,
} from "../../src/reader/session/index.ts";
import { epubLocator, type EpubLocator } from "../../src/reader/session/epub.ts";
import {
  pdfLocator,
  pdfPosition,
  type PdfLocator,
} from "../../src/reader/session/pdf.ts";

class FakeClock implements SessionClock {
  private next = 1;
  private now = 0;
  private timers = new Map<number, { at: number; delay: number; run: () => void }>();
  delays: number[] = [];

  after(callback: () => void, delay: number): number {
    const handle = this.next++;
    this.timers.set(handle, { at: this.now + delay, delay, run: callback });
    this.delays.push(delay);
    return handle;
  }

  cancel(handle: number): void {
    this.timers.delete(handle);
  }

  advance(ms: number): void {
    this.now += ms;
    for (const [handle, timer] of [...this.timers]) {
      if (timer.at > this.now) continue;
      this.timers.delete(handle);
      timer.run();
    }
  }

  pending(): number {
    return this.timers.size;
  }
}

interface Write {
  progress: number;
  locator: string | null;
}

function fakeStore(saved: string | null = null, bookmarks: Bookmark[] = []) {
  const writes: Write[] = [];
  let marks = [...bookmarks];
  let opens = 0;
  const store: ReadingSessionStore = {
    readingState: async () => ({ locator: saved }),
    recordOpen: async () => {
      opens += 1;
    },
    recordProgress: async (_bookId, progress, locator) => {
      writes.push({ progress, locator });
      return "reading";
    },
    listBookmarks: async () => [...marks],
    addBookmark: async (bookId, locator) => {
      const bookmark: Bookmark = {
        id: marks.length + 1,
        bookId,
        locator,
        createdAt: 0,
      };
      marks = [...marks, bookmark];
      return bookmark;
    },
    deleteBookmark: async (_bookId, bookmarkId) => {
      marks = marks.filter((bookmark) => bookmark.id !== bookmarkId);
    },
  };
  return { store, writes, marks: () => marks, opens: () => opens };
}

function sessionFor<P extends ReadingPosition>(
  adapter: LocatorAdapter<P>,
  store: ReadingSessionStore,
  clock: FakeClock,
) {
  return createReadingSession(1, adapter, { store, clock });
}

/**
 * One scenario per behaviour, run against one adapter.
 *
 * `expected` is the literal JSON saved today, copied from the existing library
 * format, not recomputed by the serialiser.
 */
function scenarios<P extends ReadingPosition>(
  name: string,
  adapter: LocatorAdapter<P>,
  at: (hundredths: number) => P,
  expected: (hundredths: number) => string,
) {
  describe(name, () => {
    test("open returns the saved place and records the book as open", async () => {
      const saved = at(25);
      const { store, opens } = fakeStore(adapter.serialise(saved));
      const clock = new FakeClock();
      const session = sessionFor(adapter, store, clock);

      assert.deepEqual(await session.open(), saved);
      assert.equal(opens(), 1);
    });

    test("open ignores a locator from another engine", async () => {
      const { store } = fakeStore('{"v":2,"page":3}');
      const clock = new FakeClock();
      const session = sessionFor(adapter, store, clock);

      assert.equal(await session.open(), null);
    });

    test("writes coalesce into one save after 650 ms", async () => {
      const { store, writes } = fakeStore();
      const clock = new FakeClock();
      const session = sessionFor(adapter, store, clock);

      session.goTo(at(10));
      session.goTo(at(20));
      session.goTo(at(25));

      assert.equal(clock.pending(), 1);
      assert.deepEqual(clock.delays, [650, 650, 650]);
      clock.advance(649);
      assert.equal(writes.length, 0);
      clock.advance(1);
      assert.deepEqual(writes, [
        { progress: 0.25, locator: expected(25) },
      ]);
    });

    test("close flushes the pending place at once and stops the timer", async () => {
      const { store, writes } = fakeStore();
      const clock = new FakeClock();
      const session = sessionFor(adapter, store, clock);

      session.goTo(at(25));
      session.close();

      assert.equal(clock.pending(), 0);
      assert.deepEqual(writes, [
        { progress: 0.25, locator: expected(25) },
      ]);
      clock.advance(5_000);
      assert.equal(writes.length, 1);
    });

    test("the bookmark toggle saves the place, then removes the same place", async () => {
      const { store } = fakeStore();
      const clock = new FakeClock();
      const session = sessionFor(adapter, store, clock);
      const place = at(25);

      const added = await session.toggleMark(place);
      assert.equal(added.length, 1);
      assert.equal(added[0].locator, expected(25));
      assert.equal(session.markAt(place)?.id, added[0].id);

      const removed = await session.toggleMark(place);
      assert.deepEqual(removed, []);
      assert.equal(session.markAt(place), null);
    });

    test("Finished starts at exactly 0.98 and writes immediately", async () => {
      const { store, writes } = fakeStore();
      const clock = new FakeClock();
      const session = sessionFor(adapter, store, clock);

      assert.equal(session.finished(at(97)), false);
      assert.equal(session.finished(at(98)), true);

      session.goTo(at(98));
      assert.equal(clock.pending(), 0);
      assert.deepEqual(writes, [
        { progress: 0.98, locator: expected(98) },
      ]);
      clock.advance(5_000);
      assert.equal(writes.length, 1);
    });
  });
}

scenarios<EpubLocator>(
  "EPUB locator",
  epubLocator,
  (hundredths) => ({
    v: 1,
    cfi: `epubcfi(/6/4!/4/2[${hundredths}])`,
    quote: "The rain is the real clock.",
    progress: hundredths / 100,
  }),
  (hundredths) =>
    `{"v":1,"cfi":"epubcfi(/6/4!/4/2[${hundredths}])","quote":"The rain is the real clock.","progress":${hundredths / 100}}`,
);

scenarios<PdfLocator>(
  "PDF locator",
  pdfLocator,
  (hundredths) => pdfPosition(Math.round((hundredths / 100) * 100), 100),
  (hundredths) =>
    `{"v":1,"page":${Math.round((hundredths / 100) * 100)},"progress":${hundredths / 100},"quote":"Page ${Math.round((hundredths / 100) * 100)}"}`,
);

describe("locator formats", () => {
  test("an EPUB place keeps the saved key order and omits absent keys", () => {
    assert.equal(
      epubLocator.serialise({ v: 1, cfi: "epubcfi(/6/4!/4/2)", progress: 0.5 }),
      '{"v":1,"cfi":"epubcfi(/6/4!/4/2)","progress":0.5}',
    );
  });

  test("two ranges at the same page start are the same EPUB place", () => {
    const first: EpubLocator = {
      v: 1,
      cfi: "epubcfi(/6/2!/4/2/1:0,/6/2/1:120)",
    };
    const second: EpubLocator = {
      v: 1,
      cfi: "epubcfi(/6/2!/4/2/1:0,/8/1:15)",
    };
    const earlier: EpubLocator = {
      v: 1,
      cfi: "epubcfi(/6/2!/4/6/1:0,/4/6/1:80)",
    };
    assert.equal(epubLocator.samePlace(first, second), true);
    assert.equal(epubLocator.samePlace(first, earlier), false);
  });

  test("a PDF place keeps the saved key order", () => {
    assert.equal(
      pdfLocator.serialise({ v: 1, page: 7, progress: 0.7, quote: "Page 7" }),
      '{"v":1,"page":7,"progress":0.7,"quote":"Page 7"}',
    );
  });

  test("a PDF place is a whole page", () => {
    assert.deepEqual(pdfPosition(2, 3), {
      v: 1,
      page: 2,
      progress: 2 / 3,
      quote: "Page 2",
    });
  });
});

describe("bookmark rule", () => {
  test("EPUB only bookmarks a place with a CFI", async () => {
    const { store, marks } = fakeStore();
    const clock = new FakeClock();
    const session = createReadingSession(1, epubLocator, { store, clock });

    const list = await session.toggleMark({ v: 1, quote: "only a quote" });

    assert.deepEqual(list, []);
    assert.deepEqual(marks(), []);
  });

  test("two places on the same PDF page are one bookmark", async () => {
    const { store } = fakeStore();
    const clock = new FakeClock();
    const session = createReadingSession(1, pdfLocator, { store, clock });

    await session.toggleMark(pdfPosition(4, 9));
    assert.equal(session.markAt(pdfPosition(4, 20))?.id, 1);
    assert.equal(session.markAt(pdfPosition(5, 20)), null);
  });

  test("two places with the same EPUB CFI are one bookmark", async () => {
    const { store } = fakeStore();
    const clock = new FakeClock();
    const session = createReadingSession(1, epubLocator, { store, clock });

    await session.toggleMark({ v: 1, cfi: "cfi-a", progress: 0.1 });
    assert.equal(
      session.markAt({ v: 1, cfi: "cfi-a", quote: "another view" })?.id,
      1,
    );
    assert.equal(session.markAt({ v: 1, cfi: "cfi-b" }), null);
  });
});
