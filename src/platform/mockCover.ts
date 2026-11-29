/**
 * Deterministic mock jackets for the acquisition preview.
 *
 * Kept out of `mock/platform.ts` so the mock adapter stays under its structure
 * budget. The real path returns mirror JPEGs through Rust; this only gives
 * Playwright and `vite dev` a jacket to look at.
 */
import type { LibgenResult, ResultCover } from "./types";

export interface MockCoverConfig {
  /** Cover preview scenario; defaults to whatever each row's coverUrl implies. */
  resultCoverMode?: "mixed" | "none" | "unavailable" | "loading";
  /** Per-result cover override, keyed by md5. */
  resultCovers?: Record<string, "found" | "none" | "unavailable">;
  /** Delay before a mock cover answers, so the skeleton is visible. */
  resultCoverDelayMs?: number;
  /** Extra delay for the full jacket, so the cached thumbnail is visible first. */
  resultCoverFullDelayMs?: number;
}

const MOCK_COVER_CLOTH = ["#4a2430", "#243b33", "#3a3150", "#4d3a21"];

function svgEscape(value: string): string {
  return value.replace(
    /[&<>"']/g,
    (character) =>
      ({
        "&": "&amp;",
        "<": "&lt;",
        ">": "&gt;",
        '"': "&quot;",
        "'": "&apos;",
      })[character] ?? character,
  );
}

function coverTitleLines(title: string): string[] {
  const words = title.split(/\s+/).filter(Boolean);
  const lines: string[] = [];
  let line = "";
  for (const word of words) {
    const candidate = line ? `${line} ${word}` : word;
    if (candidate.length > 20 && line) {
      lines.push(line);
      line = word;
    } else {
      line = candidate;
    }
    if (lines.length === 3) break;
  }
  if (line) lines.push(line);
  return lines.slice(0, 4);
}

/** A deterministic mock jacket, so preview screenshots look like books. */
export function mockCoverDataUrl(
  result: LibgenResult | undefined,
  md5: string,
  dimensions: { width: number; height: number },
): string {
  const title = result?.title ?? "Pocket Library";
  const authors = result?.authors.join("; ") ?? "Author unknown";
  const seed = [...md5].reduce(
    (total, character) => total + character.charCodeAt(0),
    0,
  );
  const cloth = MOCK_COVER_CLOTH[seed % MOCK_COVER_CLOTH.length];
  const lines = coverTitleLines(title);
  const text = lines
    .map(
      (line, index) =>
        `<text x="162" y="${196 + index * 34}" text-anchor="middle" fill="#ecd6a6" font-family="Georgia, serif" font-size="22">${svgEscape(line)}</text>`,
    )
    .join("");
  const svg = `<svg xmlns="http://www.w3.org/2000/svg" width="${dimensions.width}" height="${dimensions.height}" viewBox="0 0 324 500">
    <rect width="324" height="500" fill="${cloth}"/>
    <rect x="14" y="14" width="296" height="472" fill="none" stroke="#c9a86a" stroke-width="2"/>
    <rect x="22" y="22" width="280" height="456" fill="none" stroke="#c9a86a" stroke-width="1" opacity=".55"/>
    ${text}
    <path d="M120 392h84" stroke="#c9a86a" stroke-width="1.5"/>
    <text x="162" y="424" text-anchor="middle" fill="#c9a86a" font-family="Georgia, serif" font-size="12">${svgEscape(authors.slice(0, 34))}</text>
    <text x="162" y="474" text-anchor="middle" fill="#9a8058" font-family="Georgia, serif" font-size="7" letter-spacing="2">POCKET LIBRARY</text>
  </svg>`;
  return `data:image/svg+xml;charset=utf-8,${encodeURIComponent(svg)}`;
}

export async function mockResultCover(
  config: MockCoverConfig,
  md5: string,
  coverUrl: string | null,
  size: "thumb" | "full",
  results: LibgenResult[] = [],
): Promise<ResultCover> {
  if (typeof window !== "undefined") {
    const scope = window as unknown as {
      __POCKETLIBRARY_COVER_CALLS__?: string[];
    };
    scope.__POCKETLIBRARY_COVER_CALLS__ = [
      ...(scope.__POCKETLIBRARY_COVER_CALLS__ ?? []),
      `${md5}:${size}`,
    ];
  }
  const mode = config.resultCoverMode ?? "mixed";
  const delay =
    mode === "loading"
      ? Math.max(config.resultCoverDelayMs ?? 0, 60_000)
      : (config.resultCoverDelayMs ?? 0) +
        (size === "full" ? (config.resultCoverFullDelayMs ?? 0) : 0);
  if (delay > 0) {
    await new Promise((resolve) => setTimeout(resolve, delay));
  }
  if (mode === "none") return { state: "none" };
  if (mode === "unavailable") {
    return {
      state: "unavailable",
      message:
        "The mirror did not answer for this jacket. Search still works; try the cover again.",
    };
  }
  const override = config.resultCovers?.[md5];
  if (override === "none") return { state: "none" };
  if (override === "unavailable") {
    return {
      state: "unavailable",
      message:
        "The mirror did not answer for this jacket. Search still works; try the cover again.",
    };
  }
  if (override !== "found" && !coverUrl) return { state: "none" };
  const result = results.find(
    (candidate) => candidate.md5.toLowerCase() === md5.toLowerCase(),
  );
  const dims =
    size === "thumb" ? { width: 66, height: 100 } : { width: 324, height: 500 };
  return {
    state: "found",
    dataUrl: mockCoverDataUrl(result, md5, dims),
    source: result?.source ?? "libgen.li",
    ...dims,
  };
}
