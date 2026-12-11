/**
 * The selection-to-lookup helpers: one normalised word per selection,
 * and the sentence a word was found in, captured for the Define sheet.
 */
import assert from "node:assert/strict";
import { describe, test } from "node:test";

import {
  normaliseSelectionWord,
  sentenceContaining,
} from "../../src/reader/define.ts";

describe("normaliseSelectionWord", () => {
  test("lowercases and strips surrounding punctuation", () => {
    assert.equal(normaliseSelectionWord("  “Serendipity!” "), "serendipity");
    assert.equal(normaliseSelectionWord("(ephemeral),"), "ephemeral");
  });

  test("keeps inner apostrophes, straightens curly ones", () => {
    assert.equal(normaliseSelectionWord("don’t"), "don't");
    assert.equal(normaliseSelectionWord("well-known"), "well-known");
  });

  test("drops a possessive ending", () => {
    assert.equal(normaliseSelectionWord("serendipity’s"), "serendipity");
  });

  test("a phrase has no single word to look up", () => {
    assert.equal(normaliseSelectionWord("the old house"), null);
    assert.equal(normaliseSelectionWord("   "), null);
    assert.equal(normaliseSelectionWord("…"), null);
  });
});

describe("sentenceContaining", () => {
  const paragraph =
    "The rain had stopped. A strange petrichor rose from the warm pavement as Mara opened the gate.";

  test("finds the sentence holding the quote", () => {
    assert.equal(
      sentenceContaining(paragraph, "petrichor"),
      "A strange petrichor rose from the warm pavement as Mara opened the gate.",
    );
  });

  test("normalises whitespace in both inputs", () => {
    assert.equal(
      sentenceContaining("One  sentence here.\nAnother\twith petrichor in it.", "petrichor"),
      "Another with petrichor in it.",
    );
  });

  test("falls back to a bounded window when no sentence matches", () => {
    const out = sentenceContaining(paragraph, "not present at all");
    assert.equal(out, paragraph.slice(0, 320));
  });
});
