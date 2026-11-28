# Shelf type size — evidence

Screenshots behind the 0.1.25 shelf type fix (`fix/short-title-type-size`,
merged in `fa843fc`) and the before/after artifact shown at the time.

Taken at 390 x 844 with the app's mock platform: ten books, Art spines, the
titles from the reported phone shelf. `shelf-before.png` is the code before
the policy change; `shelf-after.png` is after.

| Title | Before | After |
|---|---:|---:|
| The Whisper Man | 9.5px | 11.7px |
| The Asylum | 9.5px | 14.2px |
| Found | 10.9px | 14.2px |
| I Am Pilgrim | 13.1px | 13.8px |
| Killing Kate | 12.5px | 12.5px |

The policy change itself is in `src/library/spine/layout.ts`: the width cap
went from 34% of the spine to 44% (floor 9.6px instead of 7px), and a title
classed short now grows to the shelf's glyph size, bounded at 1.2x, while
keeping the hairline track.

The harness was a throwaway spec (deleted); regenerate by booting the same ten
titles with `mockBook(..., "art")` and reading `.st` geometry after the fit.
