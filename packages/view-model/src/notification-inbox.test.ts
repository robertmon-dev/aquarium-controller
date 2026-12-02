import type { Translate } from "@aquarium/i18n";
import { describe, expect, it } from "vitest";
import { notificationTitle } from "./notification-inbox";

const t = ((key: string) => key) as Translate;
const entry = { id: 1, created_at_epoch_s: 0, kind: "temperature_low", subject: null, status: "unread" } as const;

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
