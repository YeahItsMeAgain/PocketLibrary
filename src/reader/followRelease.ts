/**
 * What the reading page says about Follow, given the release.
 *
 * The reader used to answer this inline in three places (the chase's gate, the
 * permission line and the page's own `data-follow`), which is how a release flag
 * ends up half-applied. One module answers it for all three.
 *
 * Follow's own decisions stay pure and tested in `follow.ts`; this file is the
 * only place that knows whether the *build* ships them.
 */
import { followShipped } from "./shipped";
import { followExplanation, type FollowAvailability } from "./follow";

/**
 * Whether the page should chase the voice in this build.
 *
 * A stored per-Book preference cannot turn on a feature the release holds back,
 * so the preference is only consulted when Follow ships.
 */
export function followActive(preference: boolean): boolean {
  return followShipped() && preference;
}

/**
 * The one line under the Listen bar, or null when there is nothing to say.
 *
 * A held-back release says nothing at all: inviting the listener to "tap a
 * sentence to follow again" would describe a feature that is not there.
 */
export function followLine(
  availability: FollowAvailability,
  preference: boolean,
): string | null {
  return followShipped() ? followExplanation(availability, preference) : null;
}

/**
 * The follow-related `data-*` attributes of the reading page.
 *
 * Spread onto the surface so the tests and the diagnostics read one shape
 * whether or not the release ships Follow. Returning them from here keeps the
 * three-way question ("does it ship?", "is it on?", "what is spoken?") out of
 * the reader's JSX.
 */
export function followAttributes(
  availabilityState: string,
  active: boolean,
  spoken: string | null,
): Record<string, string> {
  return {
    "data-align": availabilityState,
    "data-follow": active ? "on" : "off",
    "data-spoken": spoken ?? "",
  };
}
