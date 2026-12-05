import type { FloodStatus } from "@aquarium/api-client";
import { translator } from "@aquarium/i18n";
import { describe, expect, it } from "vitest";
import { canResetFlood, floodCard, floodMessage } from "./flood";
import { EM_DASH } from "./format";

const t = translator("pl");

describe("flood alarm", () => {
  it.each([
    [true, true, t("telemetry.floodBoth")],
    [true, false, t("telemetry.floodReservoir")],
    [false, true, t("telemetry.floodSump")],
    [false, false, t("telemetry.floodDry")],
  ] as const)("identifies reservoir=%s and sump=%s", (reservoir, sump, expected) => {
    const snapshot = {
      flood: { latched: true, probes: { reservoir, sump } },
      leak_detected: reservoir || sump,
    };
    expect(floodMessage(snapshot, t)).toBe(expected);
    expect(canResetFlood(snapshot)).toBe(!reservoir && !sump);
  });

  it("keeps an alarm visible after restart and supports older firmware", () => {
    const snapshot = { flood: { latched: true, probes: null }, leak_detected: false };
    expect(floodMessage(snapshot, t)).toBe(t("telemetry.floodUnknown"));
    expect(canResetFlood(snapshot)).toBe(false);
    expect(floodMessage({ leak_detected: true }, t)).toBe(t("telemetry.leakBody"));
    expect(floodMessage({ leak_detected: false }, t)).toBeNull();
  });
});

describe("flood card", () => {
  const card = (probes: FloodStatus["probes"], latched: boolean) =>
    floodCard({ flood: { probes, latched } }, t);

  it("has no card on firmware without the flood section", () => {
    expect(floodCard({}, t)).toBeNull();
  });

  it.each([
    [null, false, "off", "brak danych"],
    [null, true, "degraded", "pompy zablokowane, brak odczytu sond"],
    [{ reservoir: true, sump: true }, true, "degraded", "zalanie pod beczką i sumpem"],
    [{ reservoir: true, sump: false }, true, "degraded", "zalanie: pod beczką"],
    [{ reservoir: false, sump: true }, true, "degraded", "zalanie: pod sumpem"],
    [{ reservoir: false, sump: false }, true, "degraded", "blokada pomp do odblokowania"],
    [{ reservoir: false, sump: false }, false, "ok", "sucho"],
  ] as const)("probes %o, latched %s read as %s", (probes, latched, status, label) => {
    const result = card(probes, latched);
    expect(result?.status).toBe(status);
    expect(result?.statusLabel).toBe(label);
  });

  it("lists both probes and the lockout", () => {
    expect(card({ reservoir: true, sump: false }, true)?.metrics).toEqual([
      { label: "pod beczką", value: "zalanie", state: "error" },
      { label: "pod sumpem", value: "sucho", state: "success" },
      { label: "blokada pomp", value: "aktywna", state: "error" },
    ]);
  });

  it("dashes the probes without a reading", () => {
    expect(card(null, false)?.metrics).toEqual([
      { label: "pod beczką", value: EM_DASH },
      { label: "pod sumpem", value: EM_DASH },
      { label: "blokada pomp", value: "brak" },
    ]);
  });
});
