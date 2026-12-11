/**
 * The browser mock's downloadable-pack supervisor (ticket 05).
 *
 * Mirrors the shell wire contract exactly: catalog order spine, align,
 * then dictionary, tap-first intent (metered without the override parks in
 * `waitingForWifi` and moves no bytes), one transfer at a time (the others
 * wait `queued`), pause/cancel keep the received bytes, and a finished
 * transfer installs (`ready`). Absent configuration defaults every pack to
 * `ready` — the upgrade-over-installed baseline every other mock scenario
 * assumes — so a test opts into missing packs explicitly.
 *
 * Test observability mirrors the spine mock: every pack command is recorded
 * in `window.__POCKETLIBRARY_PACK_CALLS__` and `packStatus` reads are counted
 * in `__POCKETLIBRARY_PACK_STATUS_CALLS__`, so a spec can prove the gate
 * starts no downloads.
 */
import { ALIGN_BUNDLE_ID } from "../../alignSpec";
import { SPINE_BUNDLE_ID } from "../../spineSpec";
import type {
  PackBundleId,
  PackState,
  PackStatus,
  Platform,
} from "../types";

export interface MockPackCall {
  method: "packDownload" | "packPause" | "packCancel";
  bundleId: string;
  allowMetered?: boolean;
}

/**
 * Drives the mock packs without a network or device. `spine`/`align` are
 * per-bundle wire-field overrides; `online`/`metered` apply to both bundles
 * unless a bundle overrides them. Connectivity stays fixed for the scenario
 * (waiting packs resume on a real device when the network changes; here a
 * sized override tap is the way out of `waitingForWifi`).
 */
export interface MockPacksConfig {
  spine?: Partial<PackStatus>;
  align?: Partial<PackStatus>;
  dictionary?: Partial<PackStatus>;
  online?: boolean;
  metered?: boolean;
  /** Milliseconds between progress ticks while downloading (default 80). */
  stepMs?: number;
  /** Bundle ids whose first completed attempt fails; the retry succeeds. */
  failOnce?: string[];
  /** Failure text the fail-once attempt reports. */
  error?: string;
}

export interface MockPacks {
  status(): PackStatus[];
  download(bundleId: string, allowMetered: boolean): PackStatus;
  pause(bundleId: string): PackStatus;
  cancel(bundleId: string): PackStatus;
}

interface PackRuntime extends Omit<PackStatus, "state" | "error"> {
  installed: boolean;
  userStarted: boolean;
  userStopped: boolean;
  allowMetered: boolean;
  failedError: string | null;
  timer: ReturnType<typeof setTimeout> | null;
}

const DEFAULT_ERROR =
  "The download stopped before it finished. Your progress is kept — try again.";

/** The dictionary bundle id, mirrored from the shell's catalog (ticket 11). */
const DICTIONARY_BUNDLE_ID = "dictionary-en-wordnet2025-simple-v1" as const;

/** The catalog defaults: exact pins from the shell's pack catalog. */
function seedPack(
  bundleId: PackBundleId,
  title: string,
  totalBytes: number,
  downloadBytes: number,
  online: boolean,
  metered: boolean,
  override: Partial<PackStatus> | undefined,
): PackRuntime {
  const seeded: PackRuntime = {
    title,
    totalBytes,
    downloadBytes,
    receivedBytes: 0,
    online,
    metered,
    installed: false,
    userStarted: false,
    userStopped: false,
    allowMetered: false,
    failedError: null,
    timer: null,
    ...override,
    bundleId,
  };
  if (!override) {
    // No scenario for this pack: the upgrade-installed baseline.
    seeded.installed = true;
    seeded.receivedBytes = seeded.totalBytes;
    return seeded;
  }
  seeded.installed = override.state === "ready";
  if (seeded.installed && override.receivedBytes === undefined) {
    seeded.receivedBytes = seeded.totalBytes;
  }
  if (!seeded.installed && override.state === "paused") {
    seeded.userStopped = true;
  }
  if (!seeded.installed && override.state === "failed") {
    seeded.failedError =
      override.error ?? DEFAULT_ERROR;
    seeded.userStarted = true;
  }
  if (
    !seeded.installed &&
    (override.state === "waitingForWifi" ||
      override.state === "waitingForNetwork" ||
      override.state === "queued" ||
      override.state === "downloading")
  ) {
    seeded.userStarted = true;
    seeded.allowMetered =
      override.state === "queued" || override.state === "downloading";
  }
  return seeded;
}

export function createMockPacks(config: MockPacksConfig = {}): MockPacks {
  const online = config.online ?? true;
  const metered = config.metered ?? false;
  const stepMs = config.stepMs ?? 80;
  const failOnce = new Set(config.failOnce ?? []);
  const failedOnceDone = new Set<string>();
  const calls: MockPackCall[] = [];
  let statusCalls = 0;

  const expose = () => {
    if (typeof window === "undefined") return;
    const scope = window as unknown as {
      __POCKETLIBRARY_PACK_CALLS__?: MockPackCall[];
      __POCKETLIBRARY_PACK_STATUS_CALLS__?: number;
    };
    scope.__POCKETLIBRARY_PACK_CALLS__ = calls;
    scope.__POCKETLIBRARY_PACK_STATUS_CALLS__ = statusCalls;
  };
  expose();

  const mayTransfer = (pack: PackRuntime) =>
    pack.userStarted &&
    pack.online &&
    (!pack.metered || pack.allowMetered);

  const deriveState = (pack: PackRuntime): PackState => {
    if (pack.installed) return "ready";
    if (pack.timer !== null) return "downloading";
    if (pack.failedError !== null) return "failed";
    if (pack.userStarted && !mayTransfer(pack)) {
      // Mirror the Rust wire mapping: Unknown (offline+metered bools)
      // parks in waitingForWifi; only a classified Offline
      // (offline+unmetered) is waitingForNetwork.
      return pack.online || pack.metered
        ? "waitingForWifi"
        : "waitingForNetwork";
    }
    if (pack.userStarted) return "queued";
    if (pack.userStopped) return "paused";
    return "missing";
  };

  const snapshot = (pack: PackRuntime): PackStatus => {
    const state = deriveState(pack);
    return {
      bundleId: pack.bundleId,
      title: pack.title,
      state,
      receivedBytes: pack.receivedBytes,
      totalBytes: pack.totalBytes,
      downloadBytes: pack.downloadBytes,
      error: state === "failed" ? pack.failedError : null,
      online: pack.online,
      metered: pack.metered,
    };
  };

  const packs: PackRuntime[] = [
    seedPack(SPINE_BUNDLE_ID, "Spine art models", 41_229_063, 36_161_135, online, metered, config.spine),
    seedPack(ALIGN_BUNDLE_ID, "Narration alignment model", 95_286_046, 60_952_420, online, metered, config.align),
    // The dictionary pack is the raw SQLite: wire == installed (26,046,464).
    seedPack(DICTIONARY_BUNDLE_ID, "Dictionary", 26_046_464, 26_046_464, online, metered, config.dictionary),
  ];

  const find = (bundleId: string): PackRuntime => {
    const pack = packs.find((candidate) => candidate.bundleId === bundleId);
    if (!pack) {
      throw {
        code: "pack_unknown",
        message: `Unknown model download: ${bundleId}`,
      };
    }
    return pack;
  };

  const clearTimer = (pack: PackRuntime) => {
    if (pack.timer !== null) {
      clearTimeout(pack.timer);
      pack.timer = null;
    }
  };

  function schedule(pack: PackRuntime) {
    pack.timer = setTimeout(() => tick(pack), stepMs);
  }

  function startNext() {
    if (packs.some((pack) => pack.timer !== null)) return;
    const next = packs.find(
      (pack) =>
        !pack.installed &&
        pack.userStarted &&
        !pack.userStopped &&
        pack.failedError === null &&
        mayTransfer(pack),
    );
    if (next) schedule(next);
  }

  function tick(pack: PackRuntime) {
    pack.timer = null;
    if (pack.installed || !pack.userStarted) return;
    const step = Math.max(1, Math.ceil(pack.totalBytes / 6));
    const next = Math.min(pack.totalBytes, pack.receivedBytes + step);
    if (next >= pack.totalBytes && failOnce.has(pack.bundleId) && !failedOnceDone.has(pack.bundleId)) {
      // The attempt fails at the last step; bytes already received are kept
      // and the retry resumes from them.
      failedOnceDone.add(pack.bundleId);
      pack.failedError = config.error ?? DEFAULT_ERROR;
      startNext();
      return;
    }
    pack.receivedBytes = next;
    if (next >= pack.totalBytes) {
      pack.installed = true;
      pack.userStarted = false;
      pack.userStopped = false;
      pack.allowMetered = false;
      pack.failedError = null;
      startNext();
      return;
    }
    schedule(pack);
  }

  const stop = (pack: PackRuntime): PackStatus => {
    clearTimer(pack);
    if (pack.userStarted) {
      pack.userStarted = false;
      pack.userStopped = true;
      pack.allowMetered = false;
    }
    startNext();
    return snapshot(pack);
  };

  function download(bundleId: string, allowMetered: boolean): PackStatus {
    calls.push({ method: "packDownload", bundleId, allowMetered });
    expose();
    const pack = find(bundleId);
    if (pack.installed) return snapshot(pack);
    pack.userStarted = true;
    pack.userStopped = false;
    pack.allowMetered = allowMetered;
    pack.failedError = null;
    if (pack.timer === null) startNext();
    return snapshot(pack);
  }

  // A pack seeded `downloading` (or `queued` with the slot free) starts
  // moving without a tap, as a transfer the shell already began would on
  // relaunch; a second one waits queued for the slot.
  for (const [index, seededState] of [config.spine?.state, config.align?.state, config.dictionary?.state].entries()) {
    if (
      (seededState === "downloading" || seededState === "queued") &&
      !packs.some((pack) => pack.timer !== null)
    ) {
      schedule(packs[index]);
    }
  }

  return {
    status: () => {
      statusCalls += 1;
      expose();
      return packs.map(snapshot);
    },
    download,
    pause: (bundleId) => {
      calls.push({ method: "packPause", bundleId });
      expose();
      return stop(find(bundleId));
    },
    cancel: (bundleId) => {
      calls.push({ method: "packCancel", bundleId });
      expose();
      return stop(find(bundleId));
    },
  };
}

/** The pack command group, spread into the one mock adapter. */
export function mockPackCommands(
  packs: MockPacks,
): Pick<Platform, "packStatus" | "packDownload" | "packPause" | "packCancel"> {
  return {
    packStatus: async () => packs.status(),
    packDownload: async (bundleId, allowMetered) =>
      packs.download(bundleId, allowMetered),
    packPause: async (bundleId) => packs.pause(bundleId),
    packCancel: async (bundleId) => packs.cancel(bundleId),
  };
}
