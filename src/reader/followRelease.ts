/**
 * What the reading page says about Follow, given the listener's switch.
 *
 * The reader used to answer this inline in three places (the chase's gate,
 * the permission line and the page's own `data-follow`), which is how the
 * three answers drift apart. One module answers all three from the per-Book
 * preference. Follow's own decisions stay pure and tested in `follow.ts`.
 */
import { followExplanation, type FollowAvailability } from "./follow";

/**
 * Whether the page should chase the voice: exactly the listener's switch.
 */
export function followActive(preference: boolean): boolean {
  return preference;
}

/**
 * The one line under the Listen bar, or null when there is nothing to say.
 */
export function followLine(
  availability: FollowAvailability,
  preference: boolean,
): string | null {
  return followExplanation(availability, preference);
}

/**
 * The follow-related `data-*` attributes of the reading page.
 *
 * Spread onto the surface so the tests and the diagnostics read one shape:
 * the alignment state, whether Follow is on, and what is spoken.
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
