/**
 * Measure an element as it sits in layout, without a transform such as a lean
 * or a running FLIP. The transition is suspended too, so the read is the
 * settled box rather than the start of an animation.
 *
 * A caller that must not let the restored transform start an animation passes
 * `flush` so the restored value commits before the transition returns.
 */
export function measureWithoutTransform<T>(
  element: HTMLElement,
  read: (rect: DOMRect) => T,
  flush = false,
): T {
  const style = element.style;
  const savedTransform = style.transform;
  const savedTransition = style.transition;
  style.transition = "none";
  style.transform = "none";
  try {
    return read(element.getBoundingClientRect());
  } finally {
    style.transform = savedTransform;
    if (flush) void element.offsetWidth;
    style.transition = savedTransition;
  }
}
