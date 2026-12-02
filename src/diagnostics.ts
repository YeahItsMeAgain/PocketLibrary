/**
 * Small helpers shared by the diagnostics surfaces.
 *
 * The log itself lives in core; this module only decides when to nudge the
 * reader and how to turn a summary into friendly prose.
 */
import {
  platform,
  type AppInfo,
  type DiagnosticsExport,
  type DiagnosticsSummary,
} from "./platform";

export const DIAGNOSTICS_HINT_EVENT = "pocketlibrary:diagnostics-hint";

const HINT_KEY = "pocketlibrary.diagnosticsHintShown";
const HINT_AFTER_FAILURES = 3;

/** One window per identical message; the count is flushed with the next line. */
const REPEAT_WINDOW_MS = 10_000;

let sessionFailures = 0;
let captureInstalled = false;

interface RepeatedError {
  level: "error" | "warn";
  event: string;
  detail: string;
  count: number;
  startedAt: number;
  timer: number;
}

const repeatedErrors = new Map<string, RepeatedError>();

function writeError(level: "error" | "warn", event: string, detail: string) {
  void platform.logDiagnostic(level, event, detail).catch(() => {});
}

/**
 * One line per distinct JS failure per window, then one count.
 *
 * A render loop can deliver thousands of identical error events in a few
 * seconds; logging each one buries the events that explain the failure. The
 * first occurrence is kept whole, the rest are counted, and a short summary
 * follows once the burst has had its window.
 */
function noteJsError(level: "error" | "warn", event: string, detail: string) {
  // Chromium reports a ResizeObserver that resizes its own target as an error.
  // It is a layout warning, not a crash, and the reader's observers coalesce
  // now, so keep any that still arrive at warning level.
  const effective = /^ResizeObserver loop/.test(detail) ? "warn" : level;
  const key = `${event}\u0000${detail}`;
  const now = Date.now();
  const current = repeatedErrors.get(key);
  if (current && now - current.startedAt < REPEAT_WINDOW_MS) {
    current.count += 1;
    return;
  }
  if (current) {
    window.clearTimeout(current.timer);
    repeatedErrors.delete(key);
  }
  writeError(effective, event, detail);
  const entry: RepeatedError = {
    level: effective,
    event,
    detail,
    count: 0,
    startedAt: now,
    timer: 0,
  };
  entry.timer = window.setTimeout(() => {
    repeatedErrors.delete(key);
    if (entry.count === 0) return;
    const times = entry.count === 1 ? "once more" : `${entry.count} more times`;
    writeError(
      entry.level,
      entry.event,
      `${entry.detail} (repeated ${times} in ${REPEAT_WINDOW_MS / 1000}s)`,
    );
  }, REPEAT_WINDOW_MS);
  repeatedErrors.set(key, entry);
}

/**
 * Count a user-visible failure. On the third one this session, fire a
 * one-time hint event; the seen flag is stored so a reload stays quiet.
 */
export function noteFailure(): boolean {
  sessionFailures += 1;
  let shown = false;
  try {
    shown = window.localStorage.getItem(HINT_KEY) === "1";
  } catch {
    shown = false;
  }
  if (shown || sessionFailures < HINT_AFTER_FAILURES) return false;
  try {
    window.localStorage.setItem(HINT_KEY, "1");
  } catch {
    // The hint is a nicety; private storage only means it may return.
  }
  window.dispatchEvent(new CustomEvent(DIAGNOSTICS_HINT_EVENT));
  return true;
}

/** Friendly result line for a share/save attempt. */
export function diagnosticsResultNotice(result: DiagnosticsExport): string {
  if (result.cancelled) {
    return result.method === "share"
      ? "Sharing cancelled. Nothing left the app."
      : "Export cancelled. Nothing was written.";
  }
  if (result.method === "share") {
    return "Diagnostics handed to the share sheet.";
  }
  return `Saved diagnostics to ${result.fileName}.`;
}

/** Human bytes for the Settings line. */
export function formatLogSize(bytes: number): string {
  if (bytes < 1024) return `${bytes} bytes`;
  if (bytes < 1024 * 1024) return `${Math.max(1, Math.round(bytes / 1024))} KB`;
  return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
}

/** The short text behind "Copy summary". */
export function diagnosticsSummaryText(
  info: AppInfo | null,
  summary: DiagnosticsSummary,
): string {
  const version = info
    ? `${info.name} v${info.appVersion} (schema ${info.schemaVersion})`
    : "PocketLibrary";
  const last = summary.lastError
    ? summary.lastError.length > 300
      ? `${summary.lastError.slice(0, 300)}…`
      : summary.lastError
    : "none";
  return [
    version,
    `${summary.errors} ${summary.errors === 1 ? "error" : "errors"}, ${summary.warnings} ${summary.warnings === 1 ? "warning" : "warnings"} · log ${formatLogSize(summary.logBytes)}`,
    `Last error: ${last}`,
  ].join("\n");
}

/**
 * Write text with the async Clipboard API, then the legacy hidden-textarea
 * copy. Throws only when both paths fail, so the caller can offer a manual
 * selection sheet.
 */
export async function writeClipboardText(text: string): Promise<void> {
  if (navigator.clipboard?.writeText) {
    try {
      await navigator.clipboard.writeText(text);
      return;
    } catch {
      // Fall through to the legacy path.
    }
  }
  const area = document.createElement("textarea");
  area.value = text;
  area.setAttribute("readonly", "");
  area.style.position = "fixed";
  area.style.top = "0";
  area.style.left = "0";
  area.style.width = "1px";
  area.style.height = "1px";
  area.style.opacity = "0";
  document.body.appendChild(area);
  try {
    area.focus();
    area.select();
    area.setSelectionRange(0, text.length);
    const copied = document.execCommand?.("copy") ?? false;
    if (!copied) throw new Error("clipboard unavailable");
  } finally {
    area.remove();
  }
}

/** Build and copy the summary, throwing if the browser refuses both paths. */
export async function copyDiagnosticsSummary(): Promise<string> {
  const [info, summary] = await Promise.all([
    platform.appInfo().catch(() => null),
    platform.diagnosticsSummary(),
  ]);
  const text = diagnosticsSummaryText(info, summary);
  await writeClipboardText(text);
  return text;
}

/**
 * Record uncaught JS errors and unhandled rejections in the local log. Called
 * once from the entry point; command failures are already logged by the
 * platform adapter.
 */
export function installDiagnosticsCapture(): void {
  if (captureInstalled || typeof window === "undefined") return;
  captureInstalled = true;
  window.addEventListener("error", (event) => {
    const detail = `${event.message} (${event.filename || "unknown"}:${event.lineno}:${event.colno})`;
    noteJsError("error", "js_error", detail);
  });
  window.addEventListener("unhandledrejection", (event) => {
    const reason = event.reason;
    const detail =
      reason instanceof Error
        ? `${reason.name}: ${reason.message}`
        : typeof reason === "string"
          ? reason
          : (() => {
              try {
                return JSON.stringify(reason);
              } catch {
                return String(reason);
              }
            })();
    noteJsError("error", "js_unhandled_rejection", detail);
  });
}
