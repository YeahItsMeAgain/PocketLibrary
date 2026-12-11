/**
 * The word-lookup sheet: a bottom sheet over the Reader showing what the
 * selected word means — the book's own sentence first, then the plain
 * description and every main sense grouped by part of speech. Presentational
 * only; EpubReader owns the lookup state and the pause-on-open behaviour.
 */
import { useEffect, useState } from "react";

import type { DefineOutcome, DefineSense } from "../platform";

export interface DefinePanelProps {
  /** The normalised word being looked up. */
  word: string;
  /** The sentence the word was selected in, captured at tap time. */
  sentence: string;
  loading: boolean;
  outcome: DefineOutcome | null;
  onClose: () => void;
}

function missMessage(outcome: DefineOutcome): string {
  switch (outcome.reason) {
    case "offline":
      return "Not in the offline dictionary, and no connection to look it up online.";
    case "unavailable":
      return "The offline dictionary is unavailable in this build.";
    default:
      return `No definition found for “${outcome.word}” in the offline dictionary or online.`;
  }
}

function sourceLine(outcome: DefineOutcome): string {
  if (outcome.source === "online") {
    return outcome.cached
      ? "Saved from the online dictionary · Wiktionary (CC BY-SA 4.0)"
      : "Online dictionary · Wiktionary (CC BY-SA 4.0)";
  }
  return "Offline dictionary · Open English WordNet (CC BY 4.0) and Simple English Wiktionary (CC BY-SA 4.0)";
}

function grouped(senses: DefineSense[]): Array<{ pos: string; senses: DefineSense[] }> {
  const groups: Array<{ pos: string; senses: DefineSense[] }> = [];
  for (const sense of senses) {
    const last = groups[groups.length - 1];
    if (last && last.pos === sense.partOfSpeech) {
      last.senses.push(sense);
    } else {
      groups.push({ pos: sense.partOfSpeech, senses: [sense] });
    }
  }
  return groups;
}

export function DefinePanel({ word, sentence, loading, outcome, onClose }: DefinePanelProps) {
  // The lookup runs offline-first inside one platform call, so the sheet
  // cannot know the moment it goes online; a slow lookup earns the honest
  // "looking online" wording instead of spinning indefinitely.
  const [slow, setSlow] = useState(false);
  useEffect(() => {
    if (!loading) {
      setSlow(false);
      return;
    }
    const timer = window.setTimeout(() => setSlow(true), 1_500);
    return () => window.clearTimeout(timer);
  }, [loading, word]);

  const headword = outcome?.headword ?? word;

  return (
    <>
      <button
        type="button"
        className="reader-scrim"
        aria-label="Close definition"
        onClick={onClose}
      />
      <section
        className="reader-sheet reader-define-sheet"
        role="dialog"
        aria-modal="true"
        aria-label={`Definition of ${headword}`}
        data-testid="reader-define-sheet"
      >
        <div className="reader-sheet-grip" aria-hidden="true" />
        <div className="reader-define-head">
          <h2 className="reader-define-word">{headword}</h2>
          {outcome?.ipa ? (
            <span className="reader-define-ipa">{outcome.ipa}</span>
          ) : null}
          {outcome?.found ? (
            <span className="reader-define-source">
              {outcome.source === "online"
                ? outcome.cached
                  ? "Online · saved"
                  : "Online"
                : "Offline"}
            </span>
          ) : null}
          <button
            type="button"
            className="reader-pop-close reader-define-close"
            aria-label="Close definition"
            data-testid="reader-define-close"
            onClick={onClose}
          >
            ×
          </button>
        </div>

        <blockquote className="reader-define-sentence" data-testid="reader-define-sentence">
          {sentence}
        </blockquote>

        {loading ? (
          <p className="reader-define-status" role="status" data-testid="reader-define-loading">
            {slow
              ? `Not in the offline dictionary — looking up “${word}” online…`
              : `Looking up “${word}”…`}
          </p>
        ) : outcome && outcome.found ? (
          <>
            {outcome.simple ? (
              <p className="reader-define-simple" data-testid="reader-define-simple">
                {outcome.simple}
              </p>
            ) : null}
            {grouped(outcome.senses).map((group) => (
              <div className="reader-define-group" key={group.pos}>
                <h3 className="reader-define-pos">{group.pos}</h3>
                {group.senses.map((sense, index) => (
                  <div
                    className="reader-define-sense"
                    data-testid="reader-define-sense"
                    key={`${group.pos}-${index}`}
                  >
                    <p className="reader-define-gloss">{sense.gloss}</p>
                    {sense.example ? (
                      <p className="reader-define-example">“{sense.example}”</p>
                    ) : null}
                  </div>
                ))}
              </div>
            ))}
            <p className="reader-define-footer">{sourceLine(outcome)}</p>
          </>
        ) : outcome ? (
          <p className="reader-define-status" data-testid="reader-define-miss">
            {missMessage(outcome)}
          </p>
        ) : null}
      </section>
    </>
  );
}
