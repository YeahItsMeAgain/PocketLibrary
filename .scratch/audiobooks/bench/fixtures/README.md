# Bench fixtures

Everything here is public domain and fetched once, on 2026-11-29. Re-running
`make_fixtures.py` reproduces the WAVs and the sentence lists from `sources/`.

| File | What it is | Source |
|---|---|---|
| `sources/pp_01.mp3` | Pride and Prejudice, chapter 1, 5:28, 64 kbps | LibriVox item `prideandprejudice_1005_librivox`, `prideandprejudice_01_austen_64kb.mp3` |
| `sources/pp_02.mp3` | Pride and Prejudice, chapter 2, 4:55 | same item, `..._02_austen_64kb.mp3` |
| `sources/sherlock_01_full.mp3` | The Adventures of Sherlock Holmes, story 1 "A Scandal in Bohemia", 65:06 | LibriVox item `adventures_holmes`, `adventureholmes_01_doyle_64kb.mp3` |
| `sources/pg1342.txt` | Pride and Prejudice text | Project Gutenberg 1342 (mirror `mirror.csclub.uwaterloo.ca`) |
| `sources/pg1661.txt` | The Adventures of Sherlock Holmes text | Project Gutenberg 1661 (same mirror) |
| `sources/bed.mp3` | Chopin, Ballade no. 1, used only as a music bed | Internet Archive `musopen-chopin` |

## The five fixtures

| Name | Audio | Text | Why it exists |
|---|---|---|---|
| `clean` | P&P ch.1, full 5:28 | P&P ch.1, 69 sentences | Real prose, clean solo narration, a spoken LibriVox intro the text does not contain, chapter heading read aloud |
| `mp3set` | P&P ch.1 + ch.2 as two files | ch.1 + ch.2, 141 sentences | the normal LibriVox shape: N MP3s that must be stitched with an offset |
| `hard` | first 5:30 of "A Scandal in Bohemia" | the same story, trimmed to what is spoken | Victorian spelling, archaic constructions, a dense field of proper nouns (Irene Adler, Briony Lodge, von Kramm), a narrator with an accent |
| `neg` | the Doyle narration above | **P&P ch.1** | the pairing verdict: a narration of a different book must come back low-confidence |
| `music` | P&P ch.1 mixed with an orchestral bed at -20 dB | P&P ch.1 | a music bed is the most common real-world contaminant; same reference as `clean` |

`neg` and `hard` share one download: that is the point of the pair — the same
audio is confidently aligned against its own text and must be refused against
someone else's.

The `music` bed is synthesised here with `ffmpeg amix` (voice unchanged, bed at
10 % amplitude, i.e. -20 dB). It is a stress fixture, not a commercial sample:
no licensed commercial audiobook was used.
