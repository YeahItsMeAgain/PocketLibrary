import { expect, test } from "@playwright/test";

import type { LibgenResult } from "../../src/platform";
import {
  EMPTY_SEARCH_FORM,
  downloadFormatFor,
  hasSearchTerm,
  searchQueryFrom,
  searchYear,
  supportedBookFormat,
} from "../../src/search/query";

test("searchYear only accepts plausible four-digit years", () => {
  expect(searchYear("1969")).toBe(1969);
  expect(searchYear("0999")).toBeNull();
  expect(searchYear("2101")).toBeNull();
  expect(searchYear("19.69")).toBeNull();
  expect(searchYear("")).toBeNull();
});

test("supportedBookFormat only admits EPUB and PDF", () => {
  expect(supportedBookFormat(" EPUB ")).toBe("epub");
  expect(supportedBookFormat("pdf")).toBe("pdf");
  expect(supportedBookFormat("mobi")).toBeNull();
  expect(supportedBookFormat("")).toBeNull();
});

test("searchQueryFrom trims fields and keeps the page", () => {
  const form = {
    ...EMPTY_SEARCH_FORM,
    title: "  Dune  ",
    author: " Frank Herbert ",
    yearFrom: "1960",
    yearTo: "1970",
    format: " EPUB ",
  };
  expect(searchQueryFrom(form, 3)).toEqual({
    title: "Dune",
    author: "Frank Herbert",
    yearFrom: 1960,
    yearTo: 1970,
    language: "",
    format: "epub",
    media: "books",
    page: 3,
  });
  expect("query" in searchQueryFrom(form, 1)).toBe(false);
});

test("audio rows choose the audio queue format, books keep EPUB/PDF", () => {
  const row = (
    extension: string,
    media?: LibgenResult["media"],
  ): LibgenResult => ({
    md5: "key",
    title: "Title",
    authors: [],
    publisher: null,
    year: null,
    language: null,
    pages: null,
    sizeText: "",
    sizeBytes: null,
    extension,
    fileId: null,
    coverUrl: null,
    source: "source",
    mirrors: [],
    media,
  });
  expect(downloadFormatFor(row("epub", "book"))).toBe("epub");
  expect(downloadFormatFor(row("mobi"))).toBeNull();
  expect(downloadFormatFor(row("audio", "file"))).toBe("audio");
  expect(downloadFormatFor(row("mp3", "set"))).toBe("audio");
});

test("hasSearchTerm ignores blank fields and rejects pure filters", () => {
  expect(hasSearchTerm(EMPTY_SEARCH_FORM)).toBe(false);
  expect(
    hasSearchTerm({ ...EMPTY_SEARCH_FORM, format: "epub", yearFrom: "2000" }),
  ).toBe(false);
  expect(hasSearchTerm({ ...EMPTY_SEARCH_FORM, author: "Le Guin" })).toBe(true);
});
