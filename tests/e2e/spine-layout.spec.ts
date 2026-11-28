/**
 * The one spine layout policy, exercised without a browser.
 *
 * The measure here is a worked example, not the browser: every glyph advances
 * half an em. That makes each expected size, tracking and column count a
 * hand-computed consequence of the documented rules, independent of the DOM
 * and canvas adapters.
 *
 * This spec runs under `check.sh full`; the fast Playwright subset in
 * `scripts/check.sh` lists its specs explicitly and does not include it.
 */

import { expect, test } from "@playwright/test";

import {
  ART_SCRIM,
  LABEL_CHIP,
  SPINE_H,
  SPINE_W,
  artScrimCss,
  labelChipReserve,
  planAuthorFoot,
  planLabelChips,
  planTitle,
  type TypeMeasure,
} from "../../src/library/spine/layout";
import { SPINE_HEIGHT, SPINE_WIDTH } from "../../src/spineSpec";

/** Every character is half an em wide, at any font size. */
const measure: TypeMeasure = {
  advance: (text) => [...text].length * 0.5,
};

/** A shelf-title box: 160px down the spine, 30px across. */
const BOX = { run: 160, width: 30 };

test("the layout module owns the 52 x 236 spine", () => {
  expect(SPINE_W).toBe(52);
  expect(SPINE_H).toBe(236);
  // One home: the shared spec, not a second declaration.
  expect(SPINE_W).toBe(SPINE_WIDTH);
  expect(SPINE_H).toBe(SPINE_HEIGHT);
});

/**
 * Hand-worked from the policy: `maxFont = min(11.8, max(7, width * 0.34))`
 * (10.2 for this box), `target = run * 0.92` (147.2), `columnTarget =
 * run * 0.94` (150.4), a 0.12em column cap and a 0.012em short track.
 */
const TITLES: Array<{
  title: string;
  box?: { run: number; width: number };
  size: number;
  tracking: number;
  columns: number;
  short: boolean;
  note: string;
}> = [
  {
    title: "Dune",
    // Natural run 20.4px at 10.2px; even at the 0.12em cap it fills 0.17 of
    // the run, so it keeps the hairline 0.012em track and centres.
    size: 10.2,
    tracking: 0.012,
    columns: 1,
    short: true,
    note: "short title keeps its glyphs together",
  },
  {
    title: "Rock Paper Scissors",
    // Natural 96.9px against a 147.2px run. Since the Art rhythm fix the short
    // test is `natural < 0.75 x target` (110.4px), not the old capped-fill
    // ratio, so this now counts as short: hairline track, centred, not spread
    // to the 0.12em cap.
    size: 10.2,
    tracking: 0.012,
    columns: 1,
    short: true,
    note: "medium title under 75% of the run keeps its glyphs together",
  },
  {
    title: "Forty Characters Make A Long Spine Title",
    // 40 chars is 20em: 204px at 10.2. Shrinking to 147.2/20 = 7.36px is above
    // the 6.4px readable floor, so one column, no tracking needed.
    size: 7.36,
    tracking: 0,
    columns: 1,
    short: false,
    note: "one column shrinks just enough",
  },
  {
    title: "Alpha Bravo Charlie Delta Echo Foxtrot Golf Hotel India Juliet",
    // 62 chars is 31em: one column would need 4.75px, under the readable
    // floor. Two columns fit at 9.40px; each half is 31 chars (with the
    // trailing space) and is tracked 0.016em toward the 150.4px run.
    size: 9.4019,
    tracking: 0.016,
    columns: 2,
    short: false,
    note: "two balanced columns tracked to the same run",
  },
  {
    title: "Dune",
    box: { run: 160, width: 20 },
    // A narrow spine caps the glyphs at 7px; still short.
    size: 7,
    tracking: 0.012,
    columns: 1,
    short: true,
    note: "the spine width caps the glyph size",
  },
];

for (const entry of TITLES) {
  test(`title "${entry.title.slice(0, 28)}" -> ${entry.size}px / ${entry.columns} column(s)`, () => {
    const plan = planTitle(entry.title, entry.box ?? BOX, measure);
    expect(plan.size).toBeCloseTo(entry.size, 2);
    expect(plan.columns?.length ?? 1).toBe(entry.columns);
    expect(plan.short, entry.note).toBe(entry.short);
    if (entry.columns === 2) {
      // A two-column plan tracks each column, not the run as a whole.
      expect(plan.tracking).toBe(0);
      expect(plan.columns).not.toBeNull();
      for (const column of plan.columns ?? []) {
        // Each column is tracked toward the same 150.4px run, capped at
        // 0.12em; none is spread into letters. The halves differ by a
        // trailing space, so their tracks differ in the third decimal.
        expect(column.tracking).toBeCloseTo(entry.tracking, 2);
        expect(column.tracking).toBeGreaterThanOrEqual(0);
        expect(column.tracking).toBeLessThanOrEqual(0.12);
      }
    } else {
      expect(plan.tracking).toBeCloseTo(entry.tracking, 3);
    }
  });
}

test("a single long word never splits across columns", () => {
  const title = "CharacteristicallyUncharacteristically";
  const plan = planTitle(title, { run: 125, width: 27 }, measure);
  expect(plan.columns).toBeNull();
  expect(plan.size).toBeGreaterThanOrEqual(2.8);
  // The floor is a legibility goal, not a licence to clip: the run fits.
  expect(measure.advance(title) * plan.size).toBeLessThanOrEqual(125 * 0.92 + 1);
});

test("the Art author is balanced over two lines, then shrunk to fit", () => {
  const alice = planAuthorFoot("Alice Feeney", { width: 46 }, measure);
  expect(alice).toEqual({ size: 6.2, lines: ["Alice", "Feeney"] });

  // The shelf's 30px foot: "A. Very Long Author Name" splits 3/2 words and
  // only drops below 6.2px when the longest line would overflow the 0.96 fill.
  const long = planAuthorFoot("A. Very Long Author Name", { width: 30 }, measure);
  expect(long?.lines).toEqual(["A. Very Long", "Author Name"]);
  expect(long!.size).toBeLessThan(6.2);
  expect(long!.size).toBeGreaterThanOrEqual(4.2);
  expect(measure.advance(long!.lines[1]) * long!.size).toBeLessThanOrEqual(
    30 * 0.96,
  );

  expect(planAuthorFoot("   ", { width: 46 }, measure)).toBeNull();
});

test("the Art foot reserve is the same chip plan on both faces", () => {
  const two = [
    { name: "Favourite", colour: "#6e2630" },
    { name: "Book club", colour: "#214d4c" },
  ];
  expect(planLabelChips(two).map((chip) => chip.code)).toEqual([
    "FAVO",
    "BOOK",
  ]);
  const three = [
    ...two,
    { name: "Crime", colour: "#7a2826" },
  ];
  const chips = planLabelChips(three);
  expect(chips.map((chip) => chip.code)).toEqual(["FAVO", "BOOK", "+1"]);
  expect(chips[2].more).toBe(true);
  // The Art chip row is 9px high with a 1px gap; the shelf's Cloth and
  // Typography bands are 13px high with a 2px gap and an 8px inset.
  expect(LABEL_CHIP.rowHeight).toBe(9);
  expect(LABEL_CHIP.gap).toBe(1);
  expect(labelChipReserve(2)).toBe(38);
  expect(labelChipReserve(3)).toBe(53);
  expect(labelChipReserve(0)).toBe(26);
});

test("the Art scrim has one set of stops for canvas and CSS", () => {
  expect(ART_SCRIM).toEqual({ head: 0.64, mid: 0.72, tail: 0.84 });
  expect(artScrimCss()).toBe(
    "linear-gradient(180deg, rgba(22, 13, 8, 0.64) 0%, " +
      "rgba(20, 12, 7, 0.72) 45%, rgba(14, 8, 4, 0.84) 100%)",
  );
});
