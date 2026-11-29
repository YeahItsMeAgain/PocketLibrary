import type { LibgenResult, SearchQuery } from "../platform";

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
 * equally good editions. Media filtering and the merge happen before this and
 * are not touched.
 */

const EXACT = 0;
const PREFIX = 1;
const LOOSE = 2;

type Tier = typeof EXACT | typeof PREFIX | typeof LOOSE;
type Score = readonly [Tier, number];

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
  const raw = query.title.trim() || query.query.trim() || query.author.trim();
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
  return [tier, missing];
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
