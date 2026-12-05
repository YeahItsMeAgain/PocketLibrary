/**
 * Features that are built but held back from a release.
 *
 * A gate is not a preference and not an experiment: it says "this is not in
 * this version", and it reads as one line rather than as a condition sprinkled
 * through the reader. Follow is gated in 0.2.0 because it is not reliable yet —
 * the page does not consistently move to the sentence being spoken — and showing
 * a page that lies about what is being read is worse than showing no
 * page-tracking at all.
 *
 * What the gate does *not* do: it does not delete the work. The chase, the
 * alignment map, the tests and the measurements all stay, so the fix lands
 * against a codebase that still has them. Only the shipped behaviour is
 * withheld.
 *
 * To re-enable Follow, set [`FOLLOW_HELD_BACK`] to false and delete the release
 * note's "not in this release" paragraph. Nothing else knows about the gate.
 */

/** The build-time answer, replaced in a test run by the window override. */
const FOLLOW_HELD_BACK = true;

/**
 * A test may pretend the release ships Follow.
 *
 * The behaviour being gated is real code with real tests, and those tests are
 * how the fix will be checked. Rather than letting a hidden flag quietly rot
 * that coverage, the suite opts back in through one documented hook and keeps
 * asserting the true behaviour. Production never sets this, so a shipped build
 * cannot reach it — the flag is read, not trusted.
 */
function testOptIn(): boolean {
  if (typeof window === "undefined") return false;
  return (
    (window as unknown as { __POCKETLIBRARY_FOLLOW__?: boolean })
      .__POCKETLIBRARY_FOLLOW__ === true
  );
}

/**
 * Whether page-following is available in this build at all.
 *
 * Separate from the per-Book preference (`pocketLibrary.follow.<id>`): a
 * preference cannot turn on something the release does not ship.
 */
export function followShipped(): boolean {
  return testOptIn() || !FOLLOW_HELD_BACK;
}

/**
 * Whether the alignment map is a user-facing thing in this build.
 *
 * The map exists to serve Follow. With Follow held back it has no surface the
 * listener can use, so the app must not show a chip about work whose result they
 * cannot see — and must not do that work in the background.
 */
export function alignmentShipped(): boolean {
  return followShipped();
}
