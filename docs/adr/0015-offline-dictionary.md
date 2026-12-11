# A bundled trimmed dictionary, with online fallback

> **Superseded in part (ticket 11, 2026-12-11):** the dictionary is no
> longer bundled in the APK. Owner decision: it became a downloadable pack
> (the third entry in the mandatory first-launch gate catalog, ADR 0016 as
> amended), hosted as the raw, byte-identical DB on the stable `assets-v1`
> GitHub release and verified against the same pins at install. The
> bundled-delivery passages below ("ships inside the APK", "vendored …
> staged exactly like the alignment bundle", "a corrupted asset is an
> error rather than a silent download") are superseded by pack delivery.
> Everything else stands unchanged: the dataset choices, the offline
> requirement *after install* (lookups work fully offline once the pack
> lands), the online fallback for misses, and the writable installed DB
> (the online cache writes into it, so it is never re-hashed after
> install). History below is not rewritten.


Word lookup in the Reader needs definitions for English words a reader does
not know: literary vocabulary, inflected forms, and modern words, described
in English rather than translated. The app is offline-first, so the
dictionary ships inside the APK; the owner made "offline" a hard
requirement, with an automatic online lookup only for words the bundled
dictionary misses.

Measured on a 10-word sample (serendipity, ephemeral, ubiquitous, ineffable,
petrichor, smartphone, ran, children, bank, mellifluous) against the real
datasets:

- **Open English WordNet 2025, trimmed** (lemma → part of speech → gloss +
  example; 127,311 lemmas, 185,129 word-senses): found 9/10 with its
  exception files resolving `ran`/`children`; sane sense counts (bank: 18);
  current, controlled defining vocabulary; CC BY 4.0. Misses rare coinages
  such as *petrichor*.
- **Simple English Wiktionary, trimmed** (53,893 words, 73,204 senses,
  2.91 MB gzipped as SQLite): the clearest learner definitions and explicit
  form entries, but sparse literary coverage (*ineffable*, *mellifluous*
  missing). CC BY-SA 4.0.
- **GCIDE / Webster's 1913**: rejected. It has no *serendipity* headword at
  all, no modern words, inflections are cross-references only ("imp. of
  Run"), its defining vocabulary is often harder than the word defined,
  and the corpus carries GPL terms.
- **Full English Wiktionary offline**: rejected. The English source is
  3.2 GB JSONL (~0.53 GB gzipped); a trimmed build is still 100+ MB class,
  and common words explode (bank: 53 senses). Best coverage, wrong size.
- **Online only**: rejected by the offline requirement; kept as fallback
  for misses, cached locally so a word looked up online is offline next
  time.
- **Downloadable dictionary pack instead of bundling**: deferred. It saves
  ~12–18 MB of APK but needs hosting and a downloader; the separate
  app-size audit may revisit pack delivery for the dictionary together
  with the spine/align models.

Decision: bundle a normalised trimmed SQLite of WordNet + Simple English
Wiktionary (worst-case measured payloads ≤ ~18 MB added to the APK),
vendored and staged exactly like the alignment bundle (pinned SHA-256,
verified install into app-private storage, a corrupted asset is an error
rather than a silent download). Simple's plain description shows first
where present; WordNet's senses follow grouped by part of speech. The
online fallback sends only the word — never the book's sentence — and its
hits are cached in the writable app copy of the dictionary.

Consequences: the dictionary is a generated artifact with a build script
and manifest under `.scratch/word-lookup/bundle/`, regenerated when
upstream sources are re-pinned; definitions carry CC BY / CC BY-SA
attribution in `THIRD_PARTY_NOTICES.md` and in the lookup sheet itself;
rare words absent from both bundled sources depend on the online fallback.
