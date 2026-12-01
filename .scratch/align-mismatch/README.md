# Alignment mismatch on a real Book

The phone said *"Alignment stopped: mismatch: this narration does not match this
text"* for a Book the user is sure is correctly paired:

```
/home/mark/tmp/Cline, Ernest/Ready Player One/Cline, Ernest(Author) - Ready Player One (2011).epub
/home/mark/tmp/Cline, Ernest/Ready Player One/Ernest Cline - Ready Player One (Audiobook).mp3
```

## Verdict

The pair is right. The probe was wrong.

- The MP3 is 44.1 kHz stereo, ~199 kb/s, 15 h 40 min; symphonia decodes 180 s
  at 44.1 kHz with RMS 0.081. The decode is sane.
- The greedy CTC transcript is clean: *"this is one random house audio presents
  ready player one by earnest cline read for you by wil wheaton chapter one
  everyone my age remembers where they were and what they were doing when they
  first heard about the contest …"*. The model hears the book.
- The EPUB opens with advance praise, copyright and a dedication. Chapter one
  begins at 0.54% of the text (character 4133 of 771190). The proportional
  estimate for the first three minutes ends at 0.32%, so the probe compared the
  transcript with words the narrator never reads.
- Old probe: `matched / book_words` = 55 / 447 = **0.123**, below the 0.45
  threshold, so the verdict was a terminal mismatch.
- New probe (best text window of the heard length, searched ±5% of the book,
  divided by heard words): 343 / 425 = **0.807**, matched.
- The same transcript against *Pride and Prejudice*: 67 / 425 = **0.158**
  end to end, still a mismatch. The honesty of a genuine mismatch is kept.

`HYPOTHESES.csv` records each hypothesis, its one experiment and the outcome.

## Reproduce

Decompress the model and run the ignored harness:

```bash
mkdir -p /tmp/align-models
zstd -d -f .scratch/align/bundle/model.onnx.zst -o /tmp/align-models/model.onnx
cp .scratch/align/bundle/{vocab.json,config.json,preprocessor_config.json} /tmp/align-models/

ALIGN_MODELS_DIR=/tmp/align-models \
ORT_DYLIB_PATH=/path/to/libonnxruntime.so \
ALIGN_PROBE_EPUB="/home/mark/tmp/Cline, Ernest/Ready Player One/Cline, Ernest(Author) - Ready Player One (2011).epub" \
ALIGN_PROBE_MP3="/home/mark/tmp/Cline, Ernest/Ready Player One/Ernest Cline - Ready Player One (Audiobook).mp3" \
POCKETLIBRARY_TARGET_DIR=/mnt/ssd2/Projects/cargo-target-align-mismatch \
  cargo test --manifest-path core/Cargo.toml --test align_probe -- --ignored --nocapture
```

It prints the container properties, the decoded duration and RMS, the transcript,
the search region, the probe's `matched/heard` and confidence, the verdict, and
where the transcript's words actually sit in the EPUB. `ALIGN_PROBE_SECONDS`
changes the probed span (default 180).

A wrong text is the same command with `ALIGN_PROBE_EPUB` pointing at another
book; it should print a confidence well below 0.45 and `verdict mismatch`.
