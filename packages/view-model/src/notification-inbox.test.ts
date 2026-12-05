import type { Translate } from "@aquarium/i18n";
import { describe, expect, it } from "vitest";
import { notificationTitle } from "./notification-inbox";

const t = ((key: string) => key) as Translate;
const entry = { id: 1, created_at_epoch_s: 0, kind: "temperature_low", subject: null, status: "unread", run_mode: "normal" } as const;

describe("notificationTitle", () => {
  it("adds the temperature only when the alert carries one", () => {
    expect(notificationTitle({ ...entry, celsius: 22.04 }, t)).toBe("notifications.events.temperature_low · 22.0 °C");
    expect(notificationTitle({ ...entry, celsius: null }, t)).toBe("notifications.events.temperature_low");
  });
});

describe("notificationTitle of a device fault", () => {
  it("names the heater in the reader's language and a record by its key", () => {
    const heater = { ...entry, kind: "heater_sensor_fault", celsius: null, subject: "sump" } as const;
    const record = { ...entry, kind: "storage_fault", celsius: null, subject: "heat_rec" } as const;
    expect(notificationTitle(heater, t)).toBe("notifications.events.heater_sensor_fault · notifications.subjects.sump");
    expect(notificationTitle(record, t)).toBe("notifications.events.storage_fault · heat_rec");
  });
});

describe("notificationTitle in Debug mode", () => {
  it("adds Debug to entries raised in Debug mode", () => {
    const raised = { ...entry, kind: "leak_detected", celsius: null, run_mode: "debug" } as const;
    expect(notificationTitle(raised, t)).toBe("notifications.events.leak_detected · notifications.debugTag");
  });

  it("does not repeat Debug on Debug events", () => {
    const entered = { ...entry, kind: "debug_entered", celsius: null, run_mode: "debug" } as const;
    expect(notificationTitle(entered, t)).toBe("notifications.events.debug_entered");
  });

  it("shows how long Debug has lasted on a reminder", () => {
    const reminder = { ...entry, kind: "debug_reminder", celsius: null, run_mode: "debug" } as const;
    const titles = ["135", "120", "45"].map((subject) => notificationTitle({ ...reminder, subject }, t));
    expect(titles).toEqual([
      "notifications.events.debug_reminder · 2 h 15 min",
      "notifications.events.debug_reminder · 2 h",
      "notifications.events.debug_reminder · 45 min",
    ]);
  });
});
