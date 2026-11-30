import { useCallback, useEffect, useRef, useState } from "react";

import { platform, type LibgenResult, type ResultCover } from "../platform";

export type CoverSize = "thumb" | "full";
export type CoverState = ResultCover | { state: "loading" };

/**
 * A module-level preview cache shared by the result rows and the detail sheet.
 *
 * The sheet opens against the same thumbnail the row already paid for, and a
 * cover is fetched once per size until the reader asks to retry. `unavailable`
 * is cached too: a quiet Retry button is more honest than a request loop.
 */
const cache = new Map<string, CoverState>();
const inflight = new Map<string, Promise<CoverState>>();
const generations = new Map<string, number>();

/** Thumbnails arrive four at a time; the list never blocks on images. */
const MAX_CONCURRENT = 4;
let active = 0;
const waiting: Array<() => void> = [];

function cacheKey(md5: string, size: CoverSize): string {
  return `${md5.toLowerCase()}:${size}`;
}

async function withSlot<T>(task: () => Promise<T>): Promise<T> {
  if (active >= MAX_CONCURRENT) {
    await new Promise<void>((resolve) => waiting.push(resolve));
  }
  active += 1;
  try {
    return await task();
  } finally {
    active -= 1;
    const next = waiting.shift();
    if (next) next();
  }
}

function requestCover(result: LibgenResult, size: CoverSize): Promise<CoverState> {
  const key = cacheKey(result.md5, size);
  const cached = cache.get(key);
  if (cached) return Promise.resolve(cached);
  const pending = inflight.get(key);
  if (pending) return pending;

  const generation = generations.get(key) ?? 0;
  const promise = withSlot(() =>
    platform.resultCover(result.md5, result.coverUrl, size),
  )
    .catch(
      (): CoverState => ({
        state: "unavailable",
        message: "The cover could not be loaded.",
      }),
    )
    .then((outcome) => {
      if ((generations.get(key) ?? 0) === generation) {
        cache.set(key, outcome);
      }
      if (inflight.get(key) === promise) inflight.delete(key);
      return outcome;
    });
  inflight.set(key, promise);
  return promise;
}

/** The cached outcome for a size, without starting a request. */
export function peekCover(md5: string, size: CoverSize): CoverState | null {
  return cache.get(cacheKey(md5, size)) ?? null;
}

function invalidateCover(md5: string, size: CoverSize) {
  const key = cacheKey(md5, size);
  generations.set(key, (generations.get(key) ?? 0) + 1);
  cache.delete(key);
  inflight.delete(key);
}

/**
 * Resolve one result's cover. Pass `enabled: false` until the row is near the
 * viewport, so a page of 25 rows fetches only what the reader can see.
 */
export function useResultCover(
  result: LibgenResult,
  size: CoverSize,
  enabled = true,
): { cover: CoverState; retry: () => void } {
  const [cover, setCover] = useState<CoverState>(
    () => peekCover(result.md5, size) ?? { state: "loading" },
  );
  const [attempt, setAttempt] = useState(0);
  const key = cacheKey(result.md5, size);
  const { md5, coverUrl } = result;

  useEffect(() => {
    if (!enabled) return;
    const cached = peekCover(md5, size);
    if (cached) {
      setCover(cached);
      return;
    }
    if (!coverUrl) {
      const none: CoverState = { state: "none" };
      cache.set(key, none);
      setCover(none);
      return;
    }
    let cancelled = false;
    setCover({ state: "loading" });
    void requestCover(result, size).then((next) => {
      if (!cancelled) setCover(next);
    });
    return () => {
      cancelled = true;
    };
    // `attempt` is the explicit Retry trigger; `result` identity changes on
    // every search, so depend on its fields instead.
  }, [enabled, key, md5, coverUrl, size, attempt]);

  const retry = useCallback(() => {
    invalidateCover(md5, size);
    setCover({ state: "loading" });
    setAttempt((value) => value + 1);
  }, [md5, size]);

  return { cover, retry };
}

/**
 * Flip to `true` the first time the node approaches the viewport. Falls back
 * to eager loading where IntersectionObserver is unavailable.
 *
 * The margin is four hundred pixels: the ledger, the filter bar and the merged
 * source notices sit above the list, so the first row can start below the fold
 * on a phone. The margin still keeps a full page of results lazy.
 */
export function useInView<T extends Element>(margin = "400px") {
  const ref = useRef<T | null>(null);
  const [inView, setInView] = useState(false);

  useEffect(() => {
    if (inView) return;
    const node = ref.current;
    if (!node) return;
    if (typeof IntersectionObserver === "undefined") {
      setInView(true);
      return;
    }
    const observer = new IntersectionObserver(
      (entries) => {
        if (entries.some((entry) => entry.isIntersecting)) {
          setInView(true);
          observer.disconnect();
        }
      },
      { rootMargin: margin },
    );
    observer.observe(node);
    return () => observer.disconnect();
  }, [inView, margin]);

  return { ref, inView };
}
