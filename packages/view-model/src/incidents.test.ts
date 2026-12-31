import type { IncidentDto } from "@aquarium/api-client";
import { translator } from "@aquarium/i18n";
import { describe, expect, it } from "vitest";
import {
  activeDetail,
  diagnosticsTarget,
  filterBySeverity,
  groupByDay,
  historyDetail,
  incidentTitle,
  lastingSince,
} from "./incidents";

const t = translator("pl");
const epoch = (y: number, m: number, d: number, h: number, min: number) =>
  new Date(y, m - 1, d, h, min).getTime() / 1000;

function incident(overrides: Partial<IncidentDto> = {}): IncidentDto {
  return {
    id: 1,
    kind: "telemetry_missing",
    subject: null,
    severity: "warning",
    run_mode: "normal",
    started_at_epoch_s: epoch(2026, 12, 5, 18, 2),
    ended_at_epoch_s: epoch(2026, 12, 5, 18, 5),
    end_known: true,
    peak_celsius: null,
    last_reading_at_epoch_s: null,
    last_celsius: null,
    status: "unread",
    ...overrides,
  };
}

describe("incidents", () => {
  it("names the incident with its subject and a Debug tag", () => {
    expect(incidentTitle(incident(), t)).toBe("Brak telemetrii");
    expect(
      incidentTitle(
        incident({
          kind: "float_tripped",
          subject: "sump_max",
          run_mode: "debug",
        }),
        t,
      ),
    ).toBe("Zadziałał pływak · sump max · Debug");
    expect(
      incidentTitle(incident({ kind: "debug", run_mode: "debug" }), t),
    ).toBe("Tryb Debug");
    expect(
      incidentTitle(
        incident({ kind: "temperature_probe_lost", subject: "tank" }),
        t,
      ),
    ).toBe("Brak odczytu sond temperatury · zbiornik");
    expect(
      incidentTitle(incident({ kind: "temperature_probe_lost" }), t),
    ).toBe("Brak odczytu sond temperatury");
  });

  it("names the flood probe in a leak and the pump lockout", () => {
    const en = translator("en");
    expect(
      incidentTitle(incident({ kind: "leak", subject: "under_reservoir" }), en),
    ).toBe("Leak · under the barrel");
    expect(
      incidentTitle(incident({ kind: "leak", subject: "under_sump" }), en),
    ).toBe("Leak · under the sump");
    expect(
      incidentTitle(incident({ kind: "leak", subject: "under_reservoir" }), t),
    ).toBe("Wyciek · pod beczką");
    expect(
      incidentTitle(incident({ kind: "leak", subject: "under_sump" }), t),
    ).toBe("Wyciek · pod sumpem");
    expect(incidentTitle(incident({ kind: "flood_lockout" }), en)).toBe(
      "Pump lockout",
    );
    expect(incidentTitle(incident({ kind: "flood_lockout" }), t)).toBe(
      "Blokada pomp",
    );
    expect(
      incidentTitle(
        incident({
          kind: "controller_restarted",
          subject: "task_watchdog:lighting",
        }),
        t,
      ),
    ).toBe("Restart sterownika · watchdog · oświetlenie");
    expect(
      incidentTitle(
        incident({ kind: "controller_restarted", subject: "panic" }),
        t,
      ),
    ).toBe("Restart sterownika · panika");
  });

  it("translates known subjects and keeps unknown ones as they are", () => {
    const tank = incident({ kind: "heater_sensor_fault", subject: "tank" });
    expect(incidentTitle(tank, t)).toBe(
      `${t("notifications.incidents.kinds.heater_sensor_fault")} · zbiornik`,
    );
    const unknown = incident({ kind: "heater_sensor_fault", subject: "foo" });
    expect(incidentTitle(unknown, t)).toBe(
      `${t("notifications.incidents.kinds.heater_sensor_fault")} · foo`,
    );
  });

  it("shows the last reading of a lost feed and the peak of a heat wave", () => {
    const lost = incident({
      ended_at_epoch_s: null,
      last_reading_at_epoch_s: epoch(2026, 12, 5, 20, 51),
      last_celsius: 24.8,
    });
    expect(activeDetail(lost, t)).toBe("Ostatni odczyt 20:51 · temp. 24.8 °C");
    const warm = incident({
      kind: "temperature_high",
      ended_at_epoch_s: null,
      peak_celsius: 27.9,
    });
    expect(activeDetail(warm, t)).toBe("maks. 27.9 °C");
    expect(
      activeDetail(incident({ kind: "leak", ended_at_epoch_s: null }), t),
    ).toBeNull();
    const withoutTemp = incident({
      ended_at_epoch_s: null,
      last_reading_at_epoch_s: epoch(2026, 12, 5, 20, 51),
    });
    expect(activeDetail(withoutTemp, t)).toBe("Ostatni odczyt 20:51");
  });

  it("counts how long an active incident lasts", () => {
    const started = epoch(2026, 12, 5, 20, 0);
    expect(
      lastingSince(
        incident({ started_at_epoch_s: started }),
        started + 6 * 60 + 30,
      ),
    ).toBe("6 min");
    expect(
      lastingSince(
        incident({ started_at_epoch_s: started }),
        started + 80 * 60,
      ),
    ).toBe("1 h 20 min");
    expect(
      lastingSince(incident({ started_at_epoch_s: started }), started - 1),
    ).toBe("<1 min");
  });

  it("describes a finished incident by its range and duration or peak", () => {
    expect(historyDetail(incident(), t)).toBe("18:02–18:05 · 3 min");
    const warm = incident({
      kind: "temperature_high",
      started_at_epoch_s: epoch(2026, 12, 5, 14, 10),
      ended_at_epoch_s: epoch(2026, 12, 5, 14, 40),
      peak_celsius: 27.9,
    });
    expect(historyDetail(warm, t)).toBe("14:10–14:40 · maks. 27.9 °C");
    const cold = incident({ kind: "temperature_low", peak_celsius: 23.1 });
    expect(historyDetail(cold, t)).toBe("18:02–18:05 · min. 23.1 °C");
    expect(historyDetail(incident({ end_known: false }), t)).toBe(
      "18:02 · koniec nieznany",
    );
    const noPeak = incident({
      kind: "temperature_high",
      started_at_epoch_s: epoch(2026, 12, 5, 14, 10),
      ended_at_epoch_s: epoch(2026, 12, 5, 14, 40),
      peak_celsius: null,
    });
    expect(historyDetail(noPeak, t)).toBe("14:10–14:40 · 30 min");
    expect(historyDetail(incident({ ended_at_epoch_s: null }), t)).toBe(
      "18:02",
    );
    const brief = incident({
      ended_at_epoch_s: epoch(2026, 12, 5, 18, 2) + 20,
    });
    expect(historyDetail(brief, t)).toBe("18:02–18:02 · <1 min");
  });

  it("groups history by the local day it ended", () => {
    const now = new Date(2026, 11, 5, 21, 0);
    const today = incident({ id: 1 });
    const yesterday = incident({
      id: 2,
      ended_at_epoch_s: epoch(2026, 12, 4, 23, 59),
    });
    const older = incident({
      id: 3,
      ended_at_epoch_s: epoch(2026, 11, 30, 8, 0),
    });
    const sameDay = incident({
      id: 4,
      ended_at_epoch_s: epoch(2026, 12, 5, 9, 0),
    });
    const days = groupByDay([today, sameDay, yesterday, older], now, t);
    expect(
      days.map((day) => [day.label, day.incidents.map((i) => i.id)]),
    ).toEqual([
      ["Dzisiaj", [1, 4]],
      ["Wczoraj", [2]],
      ["30.11.2026", [3]],
    ]);
  });

  it("filters by severity", () => {
    const list = [
      incident({ id: 1, severity: "critical" }),
      incident({ id: 2, severity: "warning" }),
      incident({ id: 3, severity: "info" }),
    ];
    expect(filterBySeverity(list, "all").map((i) => i.id)).toEqual([1, 2, 3]);
    expect(filterBySeverity(list, "critical").map((i) => i.id)).toEqual([1]);
    expect(filterBySeverity(list, "warning").map((i) => i.id)).toEqual([2]);
  });

  it("points diagnostics at the screen that can explain the incident", () => {
    expect(diagnosticsTarget("telemetry_missing")).toBe("settings");
    expect(diagnosticsTarget("temperature_high")).toBe("history");
    expect(diagnosticsTarget("heater_sensor_fault")).toBe("history");
    expect(diagnosticsTarget("temperature_probe_lost")).toBe("history");
    expect(diagnosticsTarget("float_tripped")).toBe("dashboard");
    expect(diagnosticsTarget("debug")).toBe("debug");
    expect(diagnosticsTarget("controller_restarted")).toBe("dashboard");
    expect(diagnosticsTarget("leak")).toBe("dashboard");
    expect(diagnosticsTarget("flood_lockout")).toBe("dashboard");
    expect(diagnosticsTarget("ph_latched")).toBe("dashboard");
  });
});
