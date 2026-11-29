import type { LibgenResult, SearchQuery } from "../platform";

/** Same rule as `isAudioResult` in ./query, kept import-free for Node tests. */
function audioRow(result: LibgenResult): boolean {
  if (result.media !== undefined) return result.media !== "book";
  return ["audio", "mp3", "m4b", "m4a"].includes(
    result.extension.trim().toLowerCase(),
  );
}

/**
 * The desk's own ordering.
 *
 * Catalogues each return their own order: Libgen its search score, the
 * Internet Archive downloads, ipaudio WordPress relevance. An exact title can
 * therefore sit below a podcast that merely mentions it. The desk re-orders
 * the page it shows, without dropping a row:
 *
 * 1. an exact title (case, accents and punctuation ignored),
 * 2. a title prefix,
 * 3. a loose match, the row carrying more query words first.
 *
 * Equal rows keep the provider's order, so popularity still decides between
 * equally good editions. Within one relevance tier a measured audiobook sits
 * above one whose provider reported no length or size; an unmeasured row is
 * lowered, never hidden. Media filtering and the merge happen before this and
 * are not touched.
 */

const EXACT = 0;
const PREFIX = 1;
const LOOSE = 2;

/** Mirrors the core's floor; see `acquisition::audio_quality`. */
const MIN_AUDIO_SECONDS = 20 * 60;
const MIN_AUDIO_BYTES = 20_000_000;

type Tier = typeof EXACT | typeof PREFIX | typeof LOOSE;
type Score = readonly [Tier, number, number];

interface Target {
  term: string;
  words: string[];
}

export function sortSearchResultsByRelevance(
  results: LibgenResult[],
  query: SearchQuery,
): LibgenResult[] {
  const target = relevanceTarget(query);
  if (!target) return results;
  return [...results].sort(
    (left, right) => compare(score(left, target), score(right, target)),
  );
}

function relevanceTarget(query: SearchQuery): Target | null {
  const raw = query.title.trim() || query.author.trim();
  if (!raw) return null;
  const term = normalize(raw);
  if (!term) return null;
  return { term, words: term.split(" ") };
}

function score(result: LibgenResult, target: Target): Score {
  const candidate =
    result.title.trim().length > 0
      ? result.title
      : result.authors.join(" ");
  const normalized = normalize(candidate);
  const tier = normalized === target.term
    ? EXACT
    : normalized.startsWith(target.term)
      ? PREFIX
      : LOOSE;
  const present = new Set(normalized.split(" "));
  const missing = target.words.filter((word) => !present.has(word)).length;
  return [tier, unmeasuredRank(result), missing];
}

/** 0 measured (or a book), 1 no evidence, 2 known too short/small. */
function unmeasuredRank(result: LibgenResult): number {
  if (!audioRow(result)) return 0;
  if (result.durationSeconds !== null && result.durationSeconds !== undefined) {
    return result.durationSeconds >= MIN_AUDIO_SECONDS ? 0 : 2;
  }
  if (
    result.sizeBytes !== null &&
    result.sizeBytes !== undefined &&
    (result.parts?.length ?? 0) <= 1
  ) {
    return result.sizeBytes >= MIN_AUDIO_BYTES ? 0 : 2;
  }
  return 1;
}

function compare(left: Score, right: Score): number {
  for (let index = 0; index < left.length; index += 1) {
    const order = left[index] - right[index];
    if (order !== 0) return order;
  }
  return 0;
}

/** Case-, accent- and punctuation-insensitive text with single spaces. */
function normalize(value: string): string {
  return value
    .normalize("NFKD")
    .replace(/\p{M}/gu, "")
    .toLowerCase()
    .replace(/[^\p{L}\p{N}]+/gu, " ")
    .trim();
}
