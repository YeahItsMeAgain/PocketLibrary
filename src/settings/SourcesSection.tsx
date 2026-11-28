import { useCallback, useEffect, useState } from "react";

import { platform, type SourceStatus } from "../platform";
import "./SourcesSection.css";

function refreshedLabel(seconds: number | null): string {
  if (seconds === null) return "never";
  return new Date(seconds * 1000).toLocaleString();
}

/**
 * Status view of the domains SLUM reports, with an explicit refresh action.
 * The list is a hint for search ordering, not a promise that a download works:
 * the shard probe is still the runtime truth.
 */
export function SourcesSection() {
  const [status, setStatus] = useState<SourceStatus | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [motwEnabled, setMotwEnabled] = useState<boolean | null>(null);
  const [savingMotw, setSavingMotw] = useState(false);

  useEffect(() => {
    let alive = true;
    platform
      .sourceStatus()
      .then((next) => {
        if (alive) setStatus(next);
      })
      .catch(() => {
        if (alive) setError("Source status could not be read.");
      });
    platform
      .motwEnabled()
      .then((enabled) => {
        if (alive) setMotwEnabled(enabled);
      })
      .catch(() => {
        if (alive) setMotwEnabled(false);
      });
    return () => {
      alive = false;
    };
  }, []);

  const toggleMotw = useCallback(async (enabled: boolean) => {
    setSavingMotw(true);
    setError(null);
    try {
      setMotwEnabled(await platform.setMotwEnabled(enabled));
    } catch {
      setError("The second catalogue setting could not be saved.");
    } finally {
      setSavingMotw(false);
    }
  }, []);

  const refresh = useCallback(async () => {
    setBusy(true);
    setError(null);
    try {
      setStatus(await platform.refreshSources());
    } catch {
      setError("Source discovery could not be refreshed.");
    } finally {
      setBusy(false);
    }
  }, []);

  const libgen = status?.groups.find((group) => group.id === "libgen");
  const adopted =
    libgen?.domains.filter((domain) => domain.adopted) ?? [];
  const groups = (status?.groups ?? [])
    .filter((group) => group.id !== "libgen")
    .map((group) => {
      const protectedCount = group.domains.filter(
        (domain) => domain.state === "protected",
      ).length;
      return `${group.id}: ${group.domains.length} domain${
        group.domains.length === 1 ? "" : "s"
      }, ${protectedCount} protected`;
    });

  return (
    <section
      className="settings-section"
      aria-labelledby="settings-sources"
      data-testid="settings-sources"
    >
      <h3 id="settings-sources">Sources</h3>
      <p className="settings-note">
        Libgen domains discovered from open-slum.org. Discovery is additive: the
        compiled list remains the fallback, and nothing SLUM marks protected or
        down is added to it. A domain is a candidate, not a promise — downloads
        still probe the file shard.
      </p>
      <label className="sources-toggle" htmlFor="sources-motw-toggle">
        <input
          id="sources-motw-toggle"
          type="checkbox"
          data-testid="sources-motw-toggle"
          checked={motwEnabled ?? false}
          disabled={motwEnabled === null || savingMotw}
          onChange={(event) => void toggleMotw(event.target.checked)}
        />
        <span className="sources-toggle-body">
          <span className="sources-toggle-title">
            Also search Memory of the World
          </span>
          <span className="sources-toggle-note">
            Adds the curated library.memoryoftheworld.org catalogue to your
            searches. It stores EPUB and PDF editions that Libgen often lacks.
            Off by default: the app only contacts it when you search, never in
            the background.
          </span>
        </span>
      </label>
      {status ? (
        <>
          <p
            className="settings-value"
            data-testid="sources-refreshed"
          >
            {refreshedLabel(status.refreshedAt)}
            {status.stale ? " · stale" : ""}
            {status.generatedAt ? ` · SLUM ${status.generatedAt}` : ""}
          </p>
          <ul className="sources-list" data-testid="sources-active">
            {adopted.length === 0 ? (
              <li>No discovered Libgen domains; using the compiled list.</li>
            ) : (
              adopted.map((domain) => (
                <li key={domain.host}>
                  <code>{domain.host}</code> · {domain.state}
                  {domain.latencyMs !== null ? ` · ${domain.latencyMs} ms` : ""}
                </li>
              ))
            )}
          </ul>
          {groups.length > 0 ? (
            <p className="settings-note" data-testid="sources-groups">
              SLUM also lists {groups.join("; ")}.
            </p>
          ) : null}
          {status.lastError ? (
            <p
              className="settings-note"
              data-testid="sources-last-error"
            >
              Last refresh: {status.lastError}. Showing the last good list.
            </p>
          ) : null}
        </>
      ) : (
        <p className="settings-note" data-testid="sources-loading">
          {error ?? "Loading the last snapshot…"}
        </p>
      )}
      {error && status ? (
        <p className="action-error" role="alert">
          {error}
        </p>
      ) : null}
      <button
        type="button"
        className="secondary-action"
        data-testid="sources-refresh"
        disabled={busy}
        onClick={() => void refresh()}
      >
        {busy ? "Refreshing…" : "Refresh sources"}
      </button>
    </section>
  );
}
