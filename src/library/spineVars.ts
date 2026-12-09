import type { CSSProperties } from "react";

import type { Book } from "../platform";
import { LABEL_CHIP, labelChipReserve, planLabelChips } from "./spine/layout";

/**
 * The CSS custom properties a spine's furniture reserves, shared by the
 * shelf spine and its drag ghost so both paint the same binding.
 */

/** Non-band faces need to know what sits below the title block. */
export function spineFurnitureClass(book: Book): string {
  return `${book.labels.length > 0 ? " has-labels" : ""}${
    book.labels.length > 2 ? " many-labels" : ""
  }`;
}

export function spineFurnitureVars(book: Book): CSSProperties {
  const chips = planLabelChips(book.labels).length;
  return { "--label-count": chips } as CSSProperties;
}

/** Reserved layout space; a missing author/labels collapses the foot. */
export function spineReserveVars(book: Book): CSSProperties {
  // Cloth and Typography reserve the space actually occupied by their chips,
  // so the title+author group can centre in what is left instead of a guessed
  // 50px. Art's foot is the scrim's darkest 30%, so it needs no reserve.
  const chips = planLabelChips(book.labels).length;
  const chipRow =
    chips > LABEL_CHIP.maxRows
      ? LABEL_CHIP.compactRowHeight
      : LABEL_CHIP.rowHeight;
  return {
    "--lower-reserve": `${labelChipReserve(chips)}px`,
    // The band and chip row sizes have one home in the layout module; the
    // stylesheet reads them from here.
    "--band-row": `${LABEL_CHIP.bandRowHeight}px`,
    "--band-gap": `${LABEL_CHIP.bandGap}px`,
    "--band-inset": `${LABEL_CHIP.bandInset}px`,
    "--chip-row": `${chipRow}px`,
    "--chip-gap": `${LABEL_CHIP.gap}px`,
  } as CSSProperties;
}
