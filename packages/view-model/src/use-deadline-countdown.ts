import { useEffect, useRef, useState } from "react";
import { remainingSeconds } from "./countdown";

export function useDeadlineCountdown(
  expiresInS: number | null,
  anchorMs: number,
  onElapsed?: () => void,
): number | null {
  const [nowMs, setNowMs] = useState(() => Date.now());
  const elapsedCallback = useRef(onElapsed);

  useEffect(() => {
    elapsedCallback.current = onElapsed;
  }, [onElapsed]);

  useEffect(() => {
    if (expiresInS === null) return;

    const deadlineMs = anchorMs + expiresInS * 1000;
    let running = Date.now() < deadlineMs;

    const tick = () => {
      const current = Date.now();
      setNowMs(current);

      if (running && current >= deadlineMs) {
        running = false;
        elapsedCallback.current?.();
      }
    };

    tick();
    const timer = setInterval(tick, 1000);

    return () => clearInterval(timer);
  }, [expiresInS, anchorMs]);

  return remainingSeconds(expiresInS, anchorMs, nowMs);
}
