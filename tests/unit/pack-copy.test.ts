/**
 * Pack copy helpers: the dictionary pack (ticket 11) joins spine and align
 * in the catalog, so its plain-language description and stable short id are
 * pinned here alongside the existing packs.
 */
import assert from "node:assert/strict";
import { describe, test } from "node:test";

import {
  formatPackSize,
  packDescription,
  packShortId,
} from "../../src/assets/packCopy.ts";

describe("packDescription", () => {
  test("describes the dictionary pack in one plain sentence", () => {
    assert.equal(
      packDescription("dictionary-en-wordnet2025-simple-v1"),
      "Offline word definitions, looked up on this device.",
    );
  });

  test("keeps the spine and align descriptions", () => {
    assert.equal(
      packDescription("spine-v1"),
      "Cover art for your shelves, painted on this device.",
    );
    assert.equal(
      packDescription("align-wav2vec2-base960h-int8-en-v1"),
      "Lets a narrated book follow the voice, sentence by sentence.",
    );
    assert.equal(packDescription("something-else-v2"), "");
  });
});

describe("packShortId", () => {
  test("shortens every catalog bundle id stably", () => {
    assert.equal(packShortId("spine-v1"), "spine");
    assert.equal(packShortId("align-wav2vec2-base960h-int8-en-v1"), "align");
    assert.equal(
      packShortId("dictionary-en-wordnet2025-simple-v1"),
      "dictionary",
    );
  });
});

describe("formatPackSize", () => {
  test("formats the dictionary wire size (raw SQLite, 26,046,464 bytes)", () => {
    assert.equal(formatPackSize(26_046_464), "26 MB");
  });
});
