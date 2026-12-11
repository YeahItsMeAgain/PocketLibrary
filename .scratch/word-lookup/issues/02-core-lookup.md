# 02 — Core dictionary module, platform contract, and mock

Status: ready-for-agent
Blocked by: 01

TDD slices at the core seam first (red → green, one at a time), then the
wire contract:

1. `core/src/dictionary.rs` (+ tests beside it or in `core/tests/`):
   open a dictionary DB path; `lookup(word) -> DefineOutcome` doing
   normalisation, `form` resolution, Simple-first + WordNet senses grouped
   by part of speech, `found=false` with reason `not_found | offline |
   unavailable`.
2. Online fallback behind an internal fetcher seam: on offline miss call
   the fetcher (production: keyless Wiktionary-shaped Dictionary API via
   the existing `wreq` client; parse `word/phonetic/meanings[]`), store the
   outcome JSON in `online_cache`, return it tagged online. Cache hits
   return without network. A network failure yields reason `offline`.
   Parser tests use a captured real API fixture as the independent source
   of truth.
3. Wire types in `src/platform/types.ts` (`DefineOutcome`, `DefineSense`,
   `DefineSource`), Tauri adapter in `src/platform/tauri.ts`, and a mock
   adapter under `src/platform/mock/` with fixture entries:
   *serendipity* (offline), *petrichor* (online-shaped), *ran* → headword
   *run*, and an unknown word → `not_found`. Run the repo contract check.

Acceptance: core tests green (`cargo test` for the dictionary module);
contract check passes; mock returns the fixtures above through the same
`Platform.defineWord(word)` interface the Tauri adapter implements.

## Comments

2026-12-11: done. `core/src/dictionary.rs` with 9 unit tests green
(normalisation, Simple-first merge, `ran → run`, Simple-only fallback,
suffix rule, online cache round-trip, Dictionary API parser against a
captured real response). Ignored integration test
`core/tests/dictionary_bundle.rs` passes against the real generated DB
(`POCKETLIBRARY_DICTIONARY_DB=… cargo test -- --ignored`). Contract check
passed in the gate run. Mock fixtures live in
`src/platform/mock/platform.ts` (`defineWord`).
