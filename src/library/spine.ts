import type { Book } from "../platform";

const ROMAN_MARKS = [
  "I",
  "II",
  "III",
  "IV",
  "V",
  "VI",
  "VII",
  "VIII",
  "IX",
  "X",
  "XI",
  "XII",
] as const;

export function shelfMark(ordinal: number): string {
  return ROMAN_MARKS[ordinal] ?? String(ordinal + 1);
}

export const STATUS_LABELS: Record<Book["readingStatus"], string> = {
  unread: "Unread",
  reading: "Reading",
  finished: "Finished",
};

/* ---------------------------------------------------------------- spines */

/** Curated Victorian bindings. Spines hash into these, never random. */
const SPINE_PALETTES: ReadonlyArray<readonly [string, string]> = [
  ["#5a201c", "#2e0d0c"],
  ["#33243f", "#170f20"],
  ["#1d2f45", "#0b1623"],
  ["#7a5a26", "#402c10"],
  ["#3b2233", "#190e18"],
  ["#4b3422", "#24150c"],
  ["#3a2436", "#1a0f19"],
  ["#333a45", "#171b22"],
  ["#6b3a24", "#33170c"],
  ["#5d1f2a", "#2c0b11"],
  ["#5a2637", "#2a0f19"],
  ["#1b2740", "#0a1120"],
  ["#3d2a1d", "#1c1008"],
  ["#3a3046", "#191321"],
];

export const SPINE_GOLD = "#d8b976";
export const SPINE_INK = "#f4e6c4";
const SPINE_ORNAMENTS = ["✦", "❦", "❧", "✶"] as const;

function hashString(value: string): number {
  let hash = 2166136261;
  for (let index = 0; index < value.length; index += 1) {
    hash ^= value.charCodeAt(index);
    hash = Math.imul(hash, 16777619);
  }
  return hash >>> 0;
}

/**
 * The binding's identity hash: the one seed for its width, palette and wear.
 * It is built from the file's content hash, falling back to title and authors.
 * Placement is deliberately absent, so moving a book never changes its body.
 */
export function spineIdentitySeed(book: Book): number {
  return hashString(
    book.contentHash || `${book.title}|${book.authors.join("|")}`,
  );
}

function shade(hex: string, amount: number): string {
  const n = parseInt(hex.slice(1), 16);
  const r = Math.round(((n >> 16) & 255) * (1 - amount));
  const g = Math.round(((n >> 8) & 255) * (1 - amount));
  const b = Math.round((n & 255) * (1 - amount));
  return `#${((1 << 24) + (r << 16) + (g << 8) + b).toString(16).slice(1)}`;
}

interface SpineStyle {
  width: number;
  height: number;
  c1: string;
  c2: string;
  fontSize: string;
  ornament: string;
}

export function shelfSpineStyle(book: Book): SpineStyle {
  // Placement is deliberately not part of the seed: a book must keep its
  // width, height, palette and wear when the reader moves it to another slot.
  // The lean is a property of the row, planned by the shelf, not of the
  // binding.
  const seed = spineIdentitySeed(book);
  const palette = SPINE_PALETTES[seed % SPINE_PALETTES.length];
  const width = 27 + (seed % 8);
  const height = 198 + ((seed >>> 3) % 41);
  const offset = book.format === "pdf" ? 5 : 0;
  const alt = SPINE_PALETTES[(seed + offset) % SPINE_PALETTES.length];
  const source = book.format === "pdf" ? alt : palette;
  return {
    width,
    height,
    c1: shade(source[0], 0.16),
    c2: shade(source[1], 0.3),
    fontSize: width < 29 ? "9.6px" : width > 33 ? "10.8px" : "10.2px",
    ornament: SPINE_ORNAMENTS[seed % SPINE_ORNAMENTS.length],
  };
}

export type SpineStyleName = "art" | "cloth" | "typography";

/**
 * A missing or unknown style is the Art default.
 */
export function spineStyleName(book: Book): SpineStyleName {
  const value = book.spineStyle as string | undefined;
  return value === "cloth" || value === "typography" ? value : "art";
}

export function paintsArt(spineStyle: SpineStyleName): boolean {
  return spineStyle === "art";
}

export function surname(author: string): string {
  const parts = author.trim().split(/\s+/);
  return parts[parts.length - 1] ?? author;
}

/**
 * The 4-5 letter code a label wears on a spine. A word of five letters or
 * fewer keeps its whole word; a longer word gives its first four letters, so
 * every chip stays a readable code rather than a squeezed full name.
 */
export function spineLabelAbbr(name: string): string {
  const first = name.trim().split(/\s+/)[0] ?? name;
  const letters = first.replace(/[^A-Za-z0-9]/g, "").toUpperCase();
  if (!letters) return "·";
  return first.length > 5 ? letters.slice(0, 4) : letters;
}
