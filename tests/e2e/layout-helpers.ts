import type { Page } from "@playwright/test";

/** The page-side layout helper installed before a spec navigates. */
export interface LayoutHelpers {
  /**
   * Measure an element with its transform suspended and hand the plain layout
   * rect to `read`, so every read inside sees the same untransformed box. The
   * transform is restored before the transition, with a forced reflow so the
   * measurement itself never starts an animation.
   */
  untransformed<T>(element: HTMLElement, read: (rect: DOMRect) => T): T;
}

declare global {
  interface Window {
    __pocketLibraryLayout?: LayoutHelpers;
  }
}

const installed = new WeakSet<Page>();

/**
 * Install the page-side helper before the spec's first `goto`. A leaning spine
 * rotates every rect inside it; the drag ghost and the layout assertions need
 * the spine's own box, measured with the lean suspended. Restoring the
 * transform forces a reflow before the transition returns, or the measurement
 * itself starts an animation.
 */
export async function installLayoutHelpers(page: Page): Promise<void> {
  if (installed.has(page)) return;
  installed.add(page);
  await page.addInitScript(() => {
    const untransformed = <T,>(
      element: HTMLElement,
      read: (rect: DOMRect) => T,
    ): T => {
      const style = element.style;
      const savedTransform = style.transform;
      const savedTransition = style.transition;
      style.transition = "none";
      style.transform = "none";
      try {
        return read(element.getBoundingClientRect());
      } finally {
        style.transform = savedTransform;
        // Commit the restored transform before its transition returns, or the
        // measurement itself starts an animation.
        void element.offsetWidth;
        style.transition = savedTransition;
      }
    };
    (window as unknown as { __pocketLibraryLayout: LayoutHelpers })
      .__pocketLibraryLayout = { untransformed };
  });
}
