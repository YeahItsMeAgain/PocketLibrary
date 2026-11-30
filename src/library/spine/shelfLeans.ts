import { planLeans } from "./dressing";

/**
 * The gap the mounted row actually leaves between two spines. The planner must
 * count that real space rather than assume the stylesheet's usual 1px, because
 * a recycled case or a different shelf can be laid out with another gap.
 */
function measuredGap(spines: readonly HTMLElement[]): number {
  for (let index = 1; index < spines.length; index += 1) {
    const previous = spines[index - 1];
    const current = spines[index];
    const gap =
      current.offsetLeft - (previous.offsetLeft + previous.offsetWidth);
    if (gap >= 0) return gap;
  }
  return 0;
}

/**
 * Plan and apply a row's scattered leans.
 *
 * The lean is a property of the row, so this runs after layout, after
 * measuring the spines as they actually sit. Previous leans and margins are
 * cleared first, both so the plan sees natural widths and so a re-plan is
 * deterministic. The transform transition is suspended for the writes: this
 * runs before paint, and a re-plan must not animate the whole row.
 */
export function poseShelfLeans(strip: HTMLElement): void {
  const spines = Array.from(
    strip.querySelectorAll<HTMLElement>(":scope > .spine"),
  );
  if (spines.length === 0) return;

  const transitions = spines.map((spine) => spine.style.transition);
  for (const spine of spines) spine.style.transition = "none";

  for (const spine of spines) {
    spine.style.setProperty("--lean", "0deg");
    spine.style.transformOrigin = "";
    spine.style.marginLeft = "";
    spine.style.marginRight = "";
  }
  // Commit the cleared row before measuring, so a previous lean's reserve can
  // never make the next measurement narrower than the declared width.
  void strip.offsetWidth;

  const plan = planLeans(
    spines.map((spine) => ({
      id: Number(spine.dataset.bookId),
      width: spine.offsetWidth,
      height: spine.offsetHeight,
    })),
    strip.clientWidth,
    measuredGap(spines),
  );

  for (const spine of spines) {
    const lean = plan.get(Number(spine.dataset.bookId));
    if (!lean) {
      spine.style.setProperty("--lean", "0deg");
      spine.style.transformOrigin = "";
      continue;
    }
    spine.style.setProperty("--lean", `${lean.direction * lean.degrees}deg`);
    // The pivot is the foot corner on the lean side; the other foot corner
    // lifts, so the lowest corner stays on the board.
    spine.style.transformOrigin =
      lean.direction > 0 ? "100% 100%" : "0% 100%";
    if (lean.direction > 0) spine.style.marginRight = `${lean.footOut}px`;
    else spine.style.marginLeft = `${lean.footOut}px`;
  }

  // Establish the posed row while transitions are off, then restore them.
  // Resolving each spine's computed transform matters: the lean changes no
  // layout, so a layout flush alone can leave the new value uncommitted and
  // the restored transition then animates the whole row.
  for (const spine of spines) void spine.offsetWidth;
  for (const spine of spines) void getComputedStyle(spine).transform;
  spines.forEach((spine, index) => {
    spine.style.transition = transitions[index];
  });
}
