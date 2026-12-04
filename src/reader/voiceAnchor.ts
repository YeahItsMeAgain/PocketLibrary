/**
 * Where a listen-only Book opens: the voice's place, chosen from two reports.
 *
 * The live player is the voice's own place, but two real states are not
 * places: no player at all (Read pressed from the shelf), and a service that
 * has just started and reports 0 while it buffers. In both, the millisecond
 * the last listen saved is the honest anchor. A live 0 with nothing saved is a
 * real start at the beginning, and stays one.
 */
export function voiceAnchorMs(
  live: number | null,
  saved: number | null,
): number | null {
  if (live !== null && (live > 0 || saved === null)) return live;
  return saved;
}
