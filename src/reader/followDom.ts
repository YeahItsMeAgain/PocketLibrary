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

export async function findSentenceCfi(
  view: FoliateView,
  text: string,
): Promise<string | null> {
  if (!text.trim()) return null;
  try {
    for await (const result of view.search({
      query: text.slice(0, 80),
      draw: blankDraw,
    })) {
      if (typeof result === "string") continue;
      // A whole-book search yields one result per section: a bare CFI when a
      // section index was given, or nested `subitems` otherwise.
      const cfi = result.cfi ?? result.subitems?.[0]?.cfi;
      if (cfi) {
        view.clearSearch();
        return cfi;
      }
    }
  } catch {
    // Search is best effort; the next playback tick retries.
  }
  view.clearSearch();
  return null;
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
