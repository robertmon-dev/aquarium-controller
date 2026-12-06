import type {
  LoopHealthDto,
  LoopName,
  TankTelemetryDto,
  WatchdogState,
} from "@aquarium/api-client";
import { translator } from "@aquarium/i18n";
import { describe, expect, it } from "vitest";
import { resetLabel, watchdogCard } from "./watchdog";

const t = translator("en");

type Health = TankTelemetryDto["system_health"];

const health: Health = {
  uptime_seconds: 3700,
  wifi_rssi_dbm: -54,
  free_heap_kb: 8302,
  min_free_stack_kb: 24,
};

const loop = (
  name: LoopName,
  max: number,
  budget: number,
  silent = 100,
): LoopHealthDto => ({
  name,
  silent_ms: silent,
  max_silent_ms: max,
  budget_ms: budget,
});

const withHealth = (patch: Partial<Health>) => ({
  system_health: { ...health, ...patch },
});

const watching = (state: WatchdogState, loops: LoopHealthDto[]) =>
  withHealth({ watchdog: { state, loops } });

describe("watchdogCard", () => {
  it("shows no data without a watchdog block", () => {
    const card = watchdogCard(withHealth({}), t);
    expect(card.status).toBe("off");
    expect(card.metrics).toEqual([]);
  });

  it("is ok when armed with headroom everywhere", () => {
    const card = watchdogCard(
      withHealth({
        watchdog: {
          state: "armed",
          loops: [loop("flood", 300, 2000), loop("telemetry", 4000, 10000)],
        },
        last_reset: {
          reason: "power_on",
          unexpected: false,
          stalled_loop: null,
          boot_id: 1,
        },
      }),
      t,
    );
    expect(card.status).toBe("ok");
    expect(card.statusLabel).toBe("armed");
    expect(card.metrics.map((metric) => metric.value)).toEqual([
      "2 supervised",
      "telemetry · 40%",
      "power on",
    ]);
    expect(card.metrics[2]?.state).toBeUndefined();
  });

  it("warns about every loop past three quarters of its budget", () => {
    const card = watchdogCard(
      watching("armed", [
        loop("flood", 1900, 2000),
        loop("lighting", 50000, 60000),
        loop("pumps", 200, 2000),
      ]),
      t,
    );
    expect(card.status).toBe("degraded");
    expect(card.metrics[1]).toMatchObject({
      value: "flood · 95%",
      state: "warning",
    });
    expect(card.metrics.slice(3)).toEqual([
      { label: "lighting", value: "83%", state: "warning" },
    ]);
  });

  it("names the stalled loop and not one that has recovered", () => {
    const card = watchdogCard(
      watching("stalled", [
        loop("flood", 2500, 2000, 100),
        loop("pumps", 3000, 2000, 3000),
      ]),
      t,
    );
    expect(card.status).toBe("degraded");
    expect(card.statusLabel).toBe("stalled");
    expect(card.metrics[0]).toMatchObject({
      value: "stalled: pumps",
      state: "error",
    });
  });

  it("treats exactly three quarters of the budget as fine and a bit more as tight", () => {
    const exact = watchdogCard(watching("armed", [loop("flood", 1500, 2000)]), t);
    expect(exact.status).toBe("ok");
    expect(exact.metrics[1]).toEqual({ label: "least headroom", value: "flood · 75%" });
    expect(exact.metrics).toHaveLength(3);

    const over = watchdogCard(watching("armed", [loop("flood", 1520, 2000)]), t);
    expect(over.status).toBe("degraded");
    expect(over.metrics[1]).toMatchObject({ value: "flood · 76%", state: "warning" });
  });

  it("marks an unsupervised controller as degraded", () => {
    const card = watchdogCard(watching("unavailable", []), t);
    expect(card.status).toBe("degraded");
    expect(card.statusLabel).toBe("unsupervised");
  });

  it("shows an unknown state and an unknown loop as raw text", () => {
    const card = watchdogCard(
      withHealth({
        watchdog: {
          state: "future_state" as WatchdogState,
          loops: [loop("future_loop" as LoopName, 1900, 2000)],
        },
      }),
      t,
    );
    expect(card.statusLabel).toBe("future_state");
    expect(card.metrics[1]).toMatchObject({ value: "future_loop · 95%" });
  });

  it("does not divide by a zero budget", () => {
    const card = watchdogCard(watching("armed", [loop("flood", 500, 0)]), t);
    expect(card.status).toBe("ok");
    expect(card.metrics[1]).toMatchObject({ value: "flood · 0%" });
  });

  it("flags an unexpected last restart", () => {
    const card = watchdogCard(
      withHealth({
        watchdog: { state: "armed", loops: [] },
        last_reset: {
          reason: "task_watchdog",
          unexpected: true,
          stalled_loop: "sump_light",
          boot_id: 3,
        },
      }),
      t,
    );
    expect(card.metrics[2]).toMatchObject({
      value: "watchdog · sump light",
      state: "warning",
    });
  });
});

describe("resetLabel", () => {
  it("falls back to raw names it does not know", () => {
    expect(resetLabel("future_reason", "future_loop", t)).toBe(
      "future_reason · future_loop",
    );
  });
});
