# Sci-Hub

Papers by DOI. No search, no catalogue browse; one DOI in, one PDF out. One
mirror still serves without a captcha.

## Shape

Sci-Hub resolves a DOI to a stored paper PDF. It is not a book source, so it
does not compete with Libgen for the same items; it extends the app to papers.
Coverage is the well-known corpus that stopped growing around 2021–2022.

A useful consequence: the same DOI is what Anna's Archive's `/scidb/<doi>` route
serves, so Sci-Hub is the cheap, unauthenticated version of that lookup.

## Domains

```
https://sci-hub.su     core, PROTECTED
https://sci-hub.ru     PROTECTED
https://sci-hub.st     PROTECTED but serves papers
https://sci-hub.box    PROTECTED, 403 DDoS-Guard
https://sci-hub.red    PROTECTED
https://sci-net.xyz    PROTECTED, a different front-end
```

SLUM marks them all `PROTECTED`, which hides an important split: `.ru` and `.su`
answer with a robot check, `.st` answers with the article page.

## Lookup

```
GET https://<host>/<doi>
```

No search endpoint. The only input is a DOI; a title or ISBN does nothing.

### `sci-hub.st` works

Requesting `https://sci-hub.st/10.1038/nature12373` returned the real article
page (26,545 bytes) with a self-describing metadata block:

```html
<meta name="citation_title" content="Nanometre-scale thermometry in a living cell">
<meta name="citation_author" content="Kucsko, G.">
<meta name="citation_author" content="Maurer, P. C.">
…
<meta name="citation_publication_date" content="2013">
<meta name="citation_journal_title" content="Nature">
<meta name="citation_doi" content="10.1038/nature12373">
<meta name="citation_pdf_url" content="/storage/zero/2161/f1fa2076e55135dec9460db8704912d7/kucsko2013.pdf">
```

and the PDF embedded twice:

```html
<object type="application/pdf"
        data="/storage/zero/2161/…/kucsko2013.pdf#navpanes=0&view=FitH">
```

`citation_pdf_url` is the cleanest extraction target; the `<object data>` is the
fallback, as `libgen-mcp` does for SciDB. The path is opaque and must be scraped,
never reconstructed from the DOI.

### `sci-hub.ru` / `.su` do not

Both returned a 7 KB robot-check page:

```
<title>Sci-Hub: проверка на робота</title>
Вы робот?   Нет   Проверка   Проверка пройдена!
```

The check is JavaScript-driven; a TLS-impersonating client does not pass it. Use
`.st`, and fail over to the Anna's SciDB route if `.st` starts challenging.

## Download

```
GET https://sci-hub.st/storage/zero/2161/…/kucsko2013.pdf
    Range: bytes=0-4095
    Referer: https://sci-hub.st/10.1038/nature12373
→ 206 Partial Content
   content-type: application/pdf
   server: ddos-guard
   file: PDF document, version 1.5
```

Range works, so the existing resumable downloader can consume it directly. The
DDoS-Guard cookies (`__ddg1_` … `__ddg10_`) are set on first contact; whether
they are required for the PDF was not isolated, but a cookie jar costs nothing.

## Protection and limits

- DDoS-Guard on every host; JavaScript robot check on `.ru`/`.su`.
- No search: a DOI must come from somewhere else (the app's metadata enrichment
  or a pasted DOI).
- No books. A paper lands as a PDF and the app's PDF metadata extractor will
  treat it as a book; that is acceptable but the title/author from the citation
  meta tags are better than what the PDF carries.
- The corpus has largely stopped growing since the 2021 injunction; recent DOIs
  will miss.

## Fit

**Medium effort, separate from book search.** Model it as a distinct action:

- Input: DOI (or a DOI extracted from an Open Library/Crossref record).
- Result: one PDF result with `md5` synthetic (`scihub:<doi>`), `extension` `pdf`,
  title/authors/year from `citation_*`, `source` `sci-hub.st`.
- Download: the scraped `citation_pdf_url`, absolute-resolved against the host.

The result can reuse the existing `LibgenResult` shape without schema changes.
The UI needs a small "fetch paper" entry point rather than a search mode,
because there is nothing to search.

## Probes (2026-11-28)

```
GET https://sci-hub.st/10.1038/nature12373
→ 200, 26,545 bytes, article page, citation_pdf_url present

GET https://sci-hub.ru/10.1038/nature12373
→ 200, 7,363 bytes, robot check

GET https://sci-hub.su/10.1038/nature12373
→ 200, 7,335 bytes, robot check

GET https://sci-hub.box/10.1038/nature12373
→ 403, 902 bytes, DDoS-Guard

GET https://sci-hub.st/storage/zero/2161/…/kucsko2013.pdf  (Range 0-4095)
→ 206, application/pdf, PDF 1.5
```
