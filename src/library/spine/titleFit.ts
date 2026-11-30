import {
  planTitle,
  type TitlePlan,
  type TypeMeasure,
} from "./layout";

/**
 * The DOM face's `TypeMeasure` adapter: a detached, unwrapped probe at 100px
 * in the node's own font, measured on the axis the run is painted on. The
 * space itself (clientHeight/clientWidth) is measured by the caller; the
 * policy is the layout module's.
 */
export function domTypeMeasure(
  element: HTMLElement,
  axis: "vertical" | "horizontal",
): { measure: TypeMeasure; dispose: () => void } {
  const style = getComputedStyle(element);
  // A detached probe measures the unwrapped run at any candidate size without
  // disturbing the rendered title (and works before the columns exist).
  const probe = document.createElement("span");
  probe.setAttribute("aria-hidden", "true");
  probe.style.position = "absolute";
  probe.style.top = "0";
  probe.style.left = "-9999px";
  probe.style.visibility = "hidden";
  probe.style.pointerEvents = "none";
  probe.style.writingMode =
    axis === "vertical" ? "vertical-rl" : "horizontal-tb";
  probe.style.textOrientation = "mixed";
  probe.style.whiteSpace = "nowrap";
  probe.style.fontFamily = style.fontFamily;
  probe.style.fontSize = "100px";
  probe.style.fontWeight = style.fontWeight;
  probe.style.fontStyle = style.fontStyle;
  probe.style.fontVariantCaps = style.fontVariantCaps;
  probe.style.direction = style.direction === "rtl" ? "rtl" : "ltr";
  probe.style.unicodeBidi = "isolate";
  probe.style.letterSpacing = "0px";
  document.body.appendChild(probe);
  return {
    measure: {
      advance(text: string): number {
        probe.textContent = text;
        const range = document.createRange();
        range.selectNodeContents(probe);
        const rect = range.getBoundingClientRect();
        return (axis === "vertical" ? rect.height : rect.width) / 100;
      },
    },
    dispose: () => probe.remove(),
  };
}

/**
 * Measure the rendered title box, then let the shared policy decide the run.
 * The DOM face still measures real space; the rule is not duplicated here.
 */
export function fitSpineTitle(
  element: HTMLSpanElement,
  title: string,
  fillRun: boolean,
): TitlePlan | null {
  const spine = element.closest<HTMLElement>(".spine");
  if (!spine) return null;
  const run = element.clientHeight;
  if (run < 24) return null;
  const width = spine.clientWidth || 30;
  // The shelf rhythm is measured against the title element's full box, which is
  // taller than its content box (padding/line height).
  const boxRun = element.getBoundingClientRect().height || run;
  const { measure, dispose } = domTypeMeasure(element, "vertical");
  try {
    return planTitle(title, { run, boxRun, width, fillRun }, measure);
  } finally {
    dispose();
  }
}
