import { useEffect, useRef } from "react";

import { platform, type Download } from "../platform";
import {
  SERVICE_IDLE,
  finishedMessage,
  nextServiceStep,
  type ServiceShown,
} from "./service";

/**
 * Keep Android's download foreground service in step with the queue poll.
 *
 * The queue is the only thing that knows the bytes, so the page tells the
 * service what to draw. Every call is advisory: a rejection (desktop, browser,
 * or the dataSync allowance being spent) is already logged by the platform
 * adapter and must not disturb the queue.
 *
 * Progress is page-driven, so while Android suspends the WebView the bar keeps
 * the last value it was given. The transfer itself does not depend on the page:
 * the service holds the process and its partial wake lock, which is the part
 * that has to survive the screen going off.
 */
export function useDownloadService(downloads: Download[]): void {
  const shown = useRef<ServiceShown>(SERVICE_IDLE);

  useEffect(() => {
    const { shown: next, step } = nextServiceStep(
      shown.current,
      downloads,
      Date.now(),
    );
    shown.current = next;

    switch (step.kind) {
      case "start":
        void platform
          .downloadServiceStart(
            step.download.id,
            step.download.title,
            step.download.totalBytes,
          )
          .catch(() => {});
        return;
      case "update":
        void platform
          .downloadServiceProgress(step.download.bytes, step.download.totalBytes)
          .catch(() => {});
        return;
      case "finish":
        void platform
          .downloadServiceFinish(finishedMessage(step.download))
          .catch(() => {});
        return;
      case "stop":
        void platform.downloadServiceStop().catch(() => {});
        return;
      case "idle":
        return;
    }
  }, [downloads]);
}
