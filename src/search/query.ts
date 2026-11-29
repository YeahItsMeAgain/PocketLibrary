import type {
  ApiError,
  BookFormat,
  LibgenResult,
  MediaFilter,
  SearchQuery,
} from "../platform";

/**
 * The structured search form.
 *
 * There is no free-text box: one box meant a different thing to each
 * catalogue and matched too loosely. Every field here has a provider that can
 * honour it, and a source that cannot is named beside its status.
 */
export interface SearchForm {
  title: string;
  author: string;
  yearFrom: string;
  yearTo: string;
  language: string;
  format: string;
  media: MediaFilter;
}

export const EMPTY_SEARCH_FORM: SearchForm = {
  title: "",
  author: "",
  yearFrom: "",
  yearTo: "",
  language: "",
  format: "",
  media: "books",
};

export const SEARCH_LANGUAGES = [
  "English",
  "French",
  "German",
  "Spanish",
  "Italian",
  "Russian",
  "Portuguese",
] as const;

export const SEARCH_FORMATS = ["epub", "pdf", "audio"] as const;

export const SEARCH_MEDIA: { value: MediaFilter; label: string }[] = [
  { value: "books", label: "Books" },
  { value: "audio", label: "Audiobooks" },
  { value: "both", label: "Books and audiobooks" },
];

/** Format choices that make sense for the chosen media. */
export function formatOptions(
  media: MediaFilter,
): { value: string; label: string }[] {
  const options = [{ value: "", label: "Any format" }];
  if (media !== "audio") {
    options.push(
      { value: "epub", label: "EPUB" },
      { value: "pdf", label: "PDF" },
    );
  }
  if (media !== "books") {
    options.push({ value: "audio", label: "Audiobook" });
  }
  return options;
}

/** Keep a remembered format only while the media still offers it. */
export function formatForMedia(format: string, media: MediaFilter): string {
  return formatOptions(media).some((option) => option.value === format)
    ? format
    : "";
}

const FORM_STORAGE_KEY = "pocketlibrary.search.form";

/** The last submitted search, so returning to the desk is not a blank form. */
export function loadSearchForm(): SearchForm {
  if (typeof window === "undefined") return EMPTY_SEARCH_FORM;
  try {
    const raw = window.localStorage.getItem(FORM_STORAGE_KEY);
    if (!raw) return EMPTY_SEARCH_FORM;
    const parsed = JSON.parse(raw) as Partial<SearchForm>;
    const media: MediaFilter =
      parsed.media === "audio" || parsed.media === "both" ? parsed.media : "books";
    return {
      title: typeof parsed.title === "string" ? parsed.title : "",
      author: typeof parsed.author === "string" ? parsed.author : "",
      yearFrom: typeof parsed.yearFrom === "string" ? parsed.yearFrom : "",
      yearTo: typeof parsed.yearTo === "string" ? parsed.yearTo : "",
      language: typeof parsed.language === "string" ? parsed.language : "",
      format: formatForMedia(
        typeof parsed.format === "string" ? parsed.format : "",
        media,
      ),
      media,
    };
  } catch {
    return EMPTY_SEARCH_FORM;
  }
}

export function saveSearchForm(form: SearchForm) {
  if (typeof window === "undefined") return;
  try {
    window.localStorage.setItem(FORM_STORAGE_KEY, JSON.stringify(form));
  } catch {
    // A private WebView may refuse storage; the session still works.
  }
}

/** Pocket Library can only open EPUB and PDF; never coerce another format. */
export function supportedBookFormat(extension: string): BookFormat | null {
  const value = extension.trim().toLowerCase();
  return value === "epub" || value === "pdf" ? value : null;
}

/** True for a row the audio providers produced. */
export function isAudioResult(result: LibgenResult): boolean {
  if (result.media !== undefined) return result.media !== "book";
  return ["audio", "mp3", "m4b", "m4a"].includes(
    result.extension.trim().toLowerCase(),
  );
}

/**
 * What the download queue should be told to land. Audio rows use the core's
 * `audio` format; a book row keeps the EPUB/PDF rule.
 */
export function downloadFormatFor(result: LibgenResult): BookFormat | null {
  if (isAudioResult(result)) return "audio";
  return supportedBookFormat(result.extension);
}

/** `8h 41m` for a narration, or an empty string when the source is silent. */
export function formatDuration(seconds: number | null | undefined): string {
  if (seconds === null || seconds === undefined || seconds <= 0) return "";
  const hours = Math.floor(seconds / 3600);
  const minutes = Math.round((seconds % 3600) / 60);
  if (hours === 0) return `${minutes}m`;
  return minutes === 0 ? `${hours}h` : `${hours}h ${minutes}m`;
}

export function searchYear(value: string): number | null {
  const year = Number(value);
  return Number.isInteger(year) && year >= 1000 && year <= 2100 ? year : null;
}

export function searchQueryFrom(form: SearchForm, page: number): SearchQuery {
  return {
    title: form.title.trim(),
    author: form.author.trim(),
    yearFrom: searchYear(form.yearFrom),
    yearTo: searchYear(form.yearTo),
    language: form.language.trim(),
    format: form.format.trim().toLowerCase(),
    media: form.media,
    page,
  };
}

/** Every provider needs a title or an author; filters alone are not a search. */
export function hasSearchTerm(form: SearchForm): boolean {
  return [form.title, form.author].map((value) => value.trim()).some(Boolean);
}

/** What each audio source needs before a row can be called a book. */
export function audioSourceRule(sourceId: string): string {
  if (sourceId === "archive") {
    return "Internet Archive: music collections and items under 20 minutes or 20 MB are left out.";
  }
  if (sourceId === "ipaudio") {
    return "Goldenaudiobooks / HDAudiobooks: uploads under 20 minutes (or under 20 MB when the length is unknown) are left out.";
  }
  return "";
}

export function searchErrorCopy(error: ApiError): { title: string; body: string } {
  switch (error.code) {
    case "offline":
      return {
        title: "The desk is offline",
        body:
          "Search needs a connection. Your shelves, books and reading progress are unaffected.",
      };
    case "all_mirrors_failed":
      return {
        title: "Every mirror refused",
        body:
          "All five Libgen mirrors timed out or refused the request. Wait a moment, then try again.",
      };
    case "mirror_format_changed":
      return {
        title: "The mirror's page changed",
        body:
          "A mirror answered, but its results could not be read. Try another search, or try again later.",
      };
    case "empty_search":
      return {
        title: "Nothing to search for",
        body: "Enter a title or an author first. Filters alone cannot find a book.",
      };
    case "audio_source_unavailable":
      return {
        title: "The audiobook shelves are quiet",
        body:
          "Internet Archive and the Goldenaudiobooks / HDAudiobooks network both refused or timed out. Wait a moment, then try again.",
      };
    default:
      return {
        title: "The front desk could not answer",
        body: error.message,
      };
  }
}
