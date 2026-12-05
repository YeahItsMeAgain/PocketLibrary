/**
 * The browser side of Follow: resolve a sentence to a CFI and turn a click in
 * foliate's iframe into the sentence it landed on.
 */
import type { SentenceAlignment } from "../platform";
import { normaliseMatch, sentenceAtOffset } from "./follow";
import type { FoliateView } from "./foliate";

const SVG = "http://www.w3.org/2000/svg";

/** Search without leaving foliate's own outline overlays on the page. */
function blankDraw(): Element {
  return document.createElementNS(SVG, "g");
}

/**
 * A CFI as its numeric steps, so two points sort in document order.
 *
 * A search CFI is a range: `epubcfi(/6/2!/4/8,/1:71,/1:84)`. The section and
 * element steps come before the character offsets, so comparing the numbers
 * left to right orders points the way a reader turns pages. It is only used to
 * choose between matches of the same text; it never reaches foliate.
 */
function cfiOrder(cfi: string): number[] {
  return (cfi.match(/\d+/g) ?? []).map(Number);
}

function compareOrder(left: number[], right: number[]): number {
  const length = Math.max(left.length, right.length);
  for (let index = 0; index < length; index += 1) {
    const a = left[index] ?? 0;
    const b = right[index] ?? 0;
    if (a !== b) return a - b;
  }
  return 0;
}

function sectionOf(
  view: FoliateView,
  cfi: string | null | undefined,
): number | null {
  if (!cfi) return null;
  try {
    return view.resolveCFI(cfi).index;
  } catch {
    return null;
  }
}

/**
 * Shorter prefixes to try when the whole sentence is not in the rendered page.
 *
 * Extraction and the DOM can disagree on a non-breaking space, a footnote
 * marker or an entity, and then only part of the sentence matches. These are
 * ordered longest first, and each still resolves to a range the reader can
 * paint — a prefix paints a prefix, which is the honest result when the rest
 * cannot be found.
 */
const SEARCH_PREFIXES = [240, 160, 120, 80, 48];

export type SentenceSearchDirection = "forward" | "back" | "nearest";

export interface SentenceSearchOptions {
  /** The CFI the page was last anchored to, used to tell two matches apart. */
  near?: string | null;
  /** Where the voice is going relative to the last sentence. */
  direction?: SentenceSearchDirection;
  /**
   * The EPUB spine section the map says the sentence is in. Searching only
   * that section is what makes a repeated line ("He nodded.") resolvable and
   * keeps a phone from walking the whole book for every new sentence.
   */
  section?: number | null;
}

/**
 * The CFI for a sentence, preferring the occurrence nearest the page.
 *
 * A book repeats short sentences ("He nodded.", "Yes."). Taking the first
 * match in the whole book jumps the page back to an earlier chapter. When the
 * caller knows where the page was, follow the voice's direction from there:
 * the next occurrence ahead for forward playback, the last one behind for a
 * seek back, and the same section for a fresh open.
 *
 * When the map carries the sentence's spine section, the search is confined to
 * it. The whole book is only walked when that section has no match at all, so
 * an extraction that differs slightly from the rendered DOM still has a path.
 */
export async function findSentenceCfi(
  view: FoliateView,
  text: string,
  options: SentenceSearchOptions = {},
): Promise<string | null> {
  if (!text.trim()) return null;
  const section =
    typeof options.section === "number" && options.section >= 0
      ? options.section
      : null;
  if (section !== null) {
    const found = await searchForSentence(view, text, options, section);
    if (found) return found;
  }
  return searchForSentence(view, text, options, null);
}

async function searchForSentence(
  view: FoliateView,
  text: string,
  options: SentenceSearchOptions,
  index: number | null,
): Promise<string | null> {
  const near = options.near ?? null;
  const nearOrder = near ? cfiOrder(near) : null;
  const nearSection = sectionOf(view, near);
  const direction = options.direction ?? "nearest";
  // Query the whole sentence, not a fixed prefix. `view.search` returns a CFI
  // for exactly the text it matched, so an 80-character query painted only the
  // first 80 characters: on *Ready Player One* more than half of the aligned
  // sentences are longer, and the words past the cut never lit up ("the
  // unwashed masses could shake their heads in envy…" sits at character 80 of
  // a 160-character sentence). Shorter prefixes stay as fallbacks because an
  // extraction and the rendered DOM can differ by a non-breaking space or a
  // stripped marker; the longest query the page actually holds wins.
  const wanted = text.trim().replace(/\s+/g, " ");
  const attempts = [wanted, ...SEARCH_PREFIXES.map((length) => wanted.slice(0, length))]
    .map((candidate) => candidate.trim())
    .filter((candidate) => candidate.length > 0)
    .filter((candidate, at, all) => all.indexOf(candidate) === at);
  for (const attempt of attempts) {
    const found = await searchOnce(view, attempt, index, {
      nearOrder,
      nearSection,
      direction,
    });
    if (found) return found;
  }
  return null;
}

/** One query, resolved into the CFI the direction asks for. */
async function searchOnce(
  view: FoliateView,
  query: string,
  index: number | null,
  search: {
    nearOrder: number[] | null;
    nearSection: number | null;
    direction: SentenceSearchDirection;
  },
): Promise<string | null> {
  const { nearOrder, nearSection, direction } = search;
  let first: { cfi: string; order: number[] } | null = null;
  let behind: { cfi: string; order: number[] } | null = null;
  try {
    for await (const result of view.search({
      query,
      ...(index === null ? {} : { index }),
      draw: blankDraw,
    })) {
      if (typeof result === "string") continue;
      // A whole-book search yields one result per section: a bare CFI when a
      // section index was given, or nested `subitems` otherwise.
      const cfi = result.cfi ?? result.subitems?.[0]?.cfi;
      if (!cfi) continue;
      const candidate = { cfi, order: cfiOrder(cfi) };
      first ??= candidate;
      if (!nearOrder) break;
      const side = compareOrder(candidate.order, nearOrder);
      if (direction === "forward" && side >= 0) {
        view.clearSearch();
        return cfi;
      }
      if (direction === "back") {
        if (side <= 0) {
          behind = candidate;
          continue;
        }
        // Results arrive in document order; nothing later can be closer
        // behind the page.
        break;
      }
      if (direction === "nearest") {
        if (nearSection !== null && sectionOf(view, cfi) === nearSection) {
          view.clearSearch();
          return cfi;
        }
      }
    }
  } catch {
    // Search is best effort; the next playback tick retries.
  }
  view.clearSearch();
  if (direction === "back") return (behind ?? first)?.cfi ?? null;
  // A forward search with nothing ahead must NOT fall back to the last match
  // anywhere: on the whole-book pass that is the last occurrence in the last
  // section, so one failed search teleported the page to the end of the Book.
  // Refusing to paint is the honest answer and the next tick retries.
  if (direction === "forward") return null;
  return first?.cfi ?? null;
}

/**
 * Whether the page is still showing the sentence Follow painted.
 *
 * A jump's own container scroll can arrive long after it started: a slow
 * reflow, a layout change or a suspended WebView delays it past any fixed
 * guard window, and it then looks exactly like the listener taking the page
 * back. It is not: our jump left the page on the sentence, so a scroll that
 * still has that sentence on screen is ours. Only a scroll that moved the page
 * away from the sentence is a takeover.
 */
export function sentenceIsOnScreen(
  view: FoliateView,
  cfi: string | null | undefined,
): boolean {
  if (!cfi) return false;
  let range: Range | null = null;
  try {
    const resolved = view.resolveCFI(cfi);
    const doc = view.renderer
      ?.getContents()
      .find((content) => content.index === resolved.index)?.doc;
    if (!doc) return false;
    range = resolved.anchor(doc) as Range | null;
  } catch {
    return false;
  }
  if (!range) return false;
  const rect = range.getBoundingClientRect();
  if (!(rect.width > 0) || !(rect.height > 0)) return false;
  const frame = range.startContainer.ownerDocument?.defaultView?.frameElement;
  const frameRect =
    frame instanceof Element ? frame.getBoundingClientRect() : { left: 0, top: 0 };
  const left = frameRect.left + rect.left;
  const top = frameRect.top + rect.top;
  const width = window.innerWidth;
  const height = window.innerHeight;
  // The rendered page can be wider than the viewport (foliate lays out margin
  // columns); text outside the visible column is off screen for the listener.
  return (
    left + rect.width > 0 && left < width && top + rect.height > 0 && top < height
  );
}

function caretAt(
  doc: Document,
  x: number,
  y: number,
): { node: Node; offset: number } | null {
  const legacy = doc as Document & {
    caretRangeFromPoint?: (x: number, y: number) => Range | null;
  };
  if (typeof doc.caretPositionFromPoint === "function") {
    const position = doc.caretPositionFromPoint(x, y);
    if (position?.offsetNode) {
      return { node: position.offsetNode, offset: position.offset };
    }
  }
  const range = legacy.caretRangeFromPoint?.(x, y);
  if (range) {
    return { node: range.startContainer, offset: range.startOffset };
  }
  return null;
}

/** The sentence a tap hit, matched against the alignment's own text. */
export function sentenceFromPoint(
  doc: Document,
  x: number,
  y: number,
  sentences: readonly SentenceAlignment[],
): SentenceAlignment | null {
  if (sentences.length === 0) return null;
  const caret = caretAt(doc, x, y);
  if (!caret) return null;
  const start =
    caret.node.nodeType === Node.TEXT_NODE
      ? caret.node.parentElement
      : (caret.node as Element);
  const block = start?.closest(
    "p, li, blockquote, td, h1, h2, h3, h4, h5, h6, div",
  );
  if (!block) return null;
  const prefix = doc.createRange();
  try {
    prefix.selectNodeContents(block);
    prefix.setEnd(caret.node, caret.offset);
  } catch {
    return null;
  }
  const full = normaliseMatch(block.textContent ?? "");
  const before = normaliseMatch(prefix.toString());
  const offset = before
    ? Math.max(0, full.indexOf(before) + before.length)
    : 0;
  return sentenceAtOffset(block.textContent ?? "", offset, sentences);
}

/**
 * Is the point `fraction` of the way through `range` on screen?
 *
 * Used to decide whether a long sentence needs its page moved again: the
 * highlight covers the whole sentence, so only a check *inside* it can tell
 * that the voice has read past the bottom of the screen. A range that cannot be
 * walked answers `true` (do nothing), since a wrong "off screen" would scroll
 * the reader away for no reason.
 */
export function pointInView(
  doc: Document,
  range: Range,
  fraction: number,
): boolean {
  const text = range.toString();
  if (!text) return true;
  const o = Math.floor(Math.max(0, Math.min(1, fraction)) * text.length);
  const point = pointAtOffset(doc, range, o);
  if (!point) return true;
  // A collapsed range can report an empty rect in some engines, so measure the
  // *line* the point sits on by taking the character around it; a zero-size
  // answer must not be read as "in view".
  const probe = doc.createRange();
  const start = Math.max(0, o - 1);
  const startPoint = pointAtOffset(doc, range, start) ?? point;
  try {
    probe.setStart(startPoint.node, startPoint.offset);
    probe.setEnd(point.node, point.offset);
  } catch {
    return true;
  }
  const rects = Array.from(probe.getClientRects()).filter(
    (rect) => rect.height > 0,
  );
  const rect = rects[0] ?? probe.getBoundingClientRect();
  if (!(rect.height > 0)) return true;
  const frame = doc.defaultView?.frameElement;
  const frameRect =
    frame instanceof Element
      ? frame.getBoundingClientRect()
      : { left: 0, top: 0 };
  const top = frameRect.top + rect.top;
  const left = frameRect.left + rect.left;
  // A line is "in view" when its own box is inside the window with a little
  // room, so text under the Listen bar or the shelf edge still counts as off.
  return (
    top >= 0 &&
    top + rect.height <= window.innerHeight &&
    left >= 0 &&
    left < window.innerWidth
  );
}

/** The DOM point `offset` characters into a range's text. */
function pointAtOffset(
  doc: Document,
  range: Range,
  offset: number,
): { node: Node; offset: number } | null {
  let left = offset;
  const walker = doc.createTreeWalker(
    range.commonAncestorContainer,
    NodeFilter.SHOW_TEXT,
  );
  walker.currentNode = range.startContainer;
  for (let node: Node | null = walker.currentNode; node; node = walker.nextNode()) {
    const value = node.nodeValue ?? "";
    const from = node === range.startContainer ? range.startOffset : 0;
    const to = node === range.endContainer ? range.endOffset : value.length;
    const available = Math.max(0, to - from);
    if (left <= available) return { node, offset: from + left };
    left -= available;
  }
  return null;
}

/**
 * A CFI naming the point `fraction` of the way through `cfi`'s text.
 *
 * `goTo` scrolls to the *start* of whatever range it is given, so following the
 * voice inside a long sentence needs a range that starts where the voice is.
 * Returns null when the range cannot be walked, and the whole sentence otherwise
 * (so a failure moves to the sentence's start, not somewhere wrong).
 */
export function cfiAtFraction(
  view: FoliateView,
  cfi: string,
  fraction: number,
): string | null {
  const clamped = Math.max(0, Math.min(1, fraction));
  if (clamped <= 0) return cfi;
  let resolved: { index: number; anchor(doc: Document): unknown };
  let range: Range | null = null;
  let doc: Document | undefined;
  try {
    resolved = view.resolveCFI(cfi);
    doc = view.renderer
      ?.getContents()
      .find((content) => content.index === resolved.index)?.doc;
    if (!doc) return null;
    range = resolved.anchor(doc) as Range | null;
  } catch {
    return null;
  }
  if (!range) return null;
  const text = range.toString();
  if (!text) return cfi;
  const point = pointAtOffset(doc, range, Math.floor(text.length * clamped));
  if (!point) return null;
  const probe = doc.createRange();
  try {
    probe.setStart(point.node, point.offset);
    probe.setEnd(point.node, point.offset);
  } catch {
    return null;
  }
  try {
    return view.getCFI(resolved.index, probe);
  } catch {
    return null;
  }
}
