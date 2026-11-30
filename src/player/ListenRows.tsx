/**
 * The listening room's compact controls.
 *
 * Speed, Sleep and (when the Book has text) Follow are one hairline row each:
 * label left, current value right. Tapping a row opens its choices in place,
 * so every speed and sleep length stays one tap away without cycling blind.
 */
import { useState } from "react";

import { playbackClock, speedLabel } from "./format";

/** The speeds the room offers. */
export const SPEEDS = [0.75, 1, 1.25, 1.5, 1.75, 2] as const;
/** The sleep-timer lengths the room offers, in minutes. */
export const SLEEP_MINUTES = [15, 30, 45, 60, 90, 120] as const;

export interface FollowRow {
  /** False while the alignment cannot move the page; the row then only reports. */
  ready: boolean;
  enabled: boolean;
  /** The reader's own words for why Follow cannot run; null once aligned. */
  explanation: string | null;
  onToggle: () => void;
}

interface ListenRowsProps {
  speed: number;
  sleepMinutes: number | null;
  sleepRemainingMs: number | null;
  onSpeed: (speed: number) => void;
  onSleep: (minutes: number | null) => void;
  follow: FollowRow | null;
}

type OpenRow = "speed" | "sleep" | null;

export function ListenRows({
  speed,
  sleepMinutes,
  sleepRemainingMs,
  onSpeed,
  onSleep,
  follow,
}: ListenRowsProps) {
  const [open, setOpen] = useState<OpenRow>(null);
  const toggle = (row: Exclude<OpenRow, null>) =>
    setOpen((current) => (current === row ? null : row));

  return (
    <div className="listen-rows">
      <div className="listen-row-group">
        <button
          type="button"
          className="listen-row"
          data-testid="listen-speed"
          aria-expanded={open === "speed"}
          aria-controls="listen-speed-options"
          onClick={() => toggle("speed")}
        >
          <span className="listen-row-label">Speed</span>
          <span className="listen-row-value" data-testid="listen-speed-value">
            {speedLabel(speed)}
          </span>
          <span className="listen-row-marker" aria-hidden="true">
            ⌄
          </span>
        </button>
        {open === "speed" ? (
          <div
            className="listen-row-options"
            id="listen-speed-options"
            role="group"
            aria-label="Playback speed"
          >
            {SPEEDS.map((value) => (
              <button
                key={value}
                type="button"
                className="listen-row-option"
                data-testid={`listen-speed-${value}`}
                aria-pressed={Math.abs(speed - value) < 0.001}
                onClick={() => onSpeed(value)}
              >
                {speedLabel(value)}
              </button>
            ))}
          </div>
        ) : null}
      </div>

      <div className="listen-row-group">
        <button
          type="button"
          className="listen-row"
          data-testid="listen-sleep"
          aria-expanded={open === "sleep"}
          aria-controls="listen-sleep-options"
          onClick={() => toggle("sleep")}
        >
          <span className="listen-row-label">Sleep</span>
          <span className="listen-row-value" data-testid="listen-sleep-value">
            {sleepMinutes === null ? "Off" : `${sleepMinutes}m`}
            {sleepRemainingMs !== null ? (
              <em data-testid="listen-sleep-remaining">
                {playbackClock(sleepRemainingMs)}
              </em>
            ) : null}
          </span>
          <span className="listen-row-marker" aria-hidden="true">
            ⌄
          </span>
        </button>
        {open === "sleep" ? (
          <div
            className="listen-row-options"
            id="listen-sleep-options"
            role="group"
            aria-label="Sleep timer"
          >
            <button
              type="button"
              className="listen-row-option"
              data-testid="listen-sleep-off"
              aria-pressed={sleepMinutes === null}
              onClick={() => onSleep(null)}
            >
              Off
            </button>
            {SLEEP_MINUTES.map((minutes) => (
              <button
                key={minutes}
                type="button"
                className="listen-row-option"
                data-testid={`listen-sleep-${minutes}`}
                aria-pressed={sleepMinutes === minutes}
                onClick={() => onSleep(minutes)}
              >
                {minutes}m
              </button>
            ))}
          </div>
        ) : null}
      </div>

      {follow ? (
        <div className="listen-row-group">
          <button
            type="button"
            className="listen-row"
            data-testid="listen-follow"
            aria-pressed={follow.ready ? follow.enabled : undefined}
            aria-describedby={follow.explanation ? "listen-follow-note" : undefined}
            disabled={!follow.ready}
            onClick={follow.onToggle}
          >
            <span className="listen-row-label">Follow</span>
            <span className="listen-row-value" data-testid="listen-follow-value">
              {follow.ready ? (follow.enabled ? "on" : "off") : "off"}
            </span>
          </button>
          {follow.explanation ? (
            <p
              className="listen-follow-note"
              id="listen-follow-note"
              data-testid="listen-follow-note"
            >
              {follow.explanation}
            </p>
          ) : null}
        </div>
      ) : null}
    </div>
  );
}
