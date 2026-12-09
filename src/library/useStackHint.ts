import { useCallback, useState } from "react";

import { STACK_HINT_KEY } from "./useShelfDrag";

/**
 * The stack lesson's visibility, kept out of the wall: shown until the
 * first successful stack commit dismisses it — never by a press, which is
 * what the older drag hint did while teaching nothing.
 */
export function useStackHint() {
  const [showStackHint, setShowStackHint] = useState(() => {
    try {
      return window.localStorage.getItem(STACK_HINT_KEY) !== "1";
    } catch {
      return true;
    }
  });
  const dismissStackHint = useCallback(() => {
    setShowStackHint(false);
    try {
      window.localStorage.setItem(STACK_HINT_KEY, "1");
    } catch {
      // A private WebView may refuse storage; the hint simply returns.
    }
  }, []);
  return { showStackHint, dismissStackHint };
}
