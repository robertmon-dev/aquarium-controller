import { afterEach, expect, it, vi } from "vitest";
import { ZodError } from "zod";
import { readAllIncidents, readIncidents, setIncidentStatus } from "./incidents";

afterEach(() => vi.unstubAllGlobals());

const incident = {
  id: 7,
  kind: "temperature_high",
  subject: null,
  severity: "warning",
  run_mode: "normal",
  started_at_epoch_s: 1_750_000_000,
  ended_at_epoch_s: 1_750_001_800,
  end_known: true,
  peak_celsius: 27.9,
  last_reading_at_epoch_s: null,
  last_celsius: null,
  status: "unread",
} as const;

it("reads the incidents of the given stack", async () => {
  const fetchImpl = vi.fn<typeof fetch>(async () =>
    Response.json({ unread: 1, active: [], history: [incident] }),
  );
  vi.stubGlobal("fetch", fetchImpl);
  const read = await readIncidents("http://stack:8080", new AbortController().signal);
  expect(read.history[0]?.peak_celsius).toBe(27.9);
  expect(fetchImpl.mock.calls[0]?.[0]).toBe("http://stack:8080/iron-vox/incidents");
});

it("changes statuses with the device token", async () => {
  const fetchImpl = vi.fn<typeof fetch>(async () => Response.json({ ...incident, status: "read" }));
  vi.stubGlobal("fetch", fetchImpl);
  await setIncidentStatus("", 7, "read", "token");
  await readAllIncidents("", "token");
  expect(fetchImpl.mock.calls.map(([url, init]) => [url, init?.method, init?.body])).toEqual([
    ["/iron-vox/incidents/7", "PATCH", '{"status":"read"}'],
    ["/iron-vox/incidents/read-all", "POST", undefined],
  ]);
  expect(fetchImpl.mock.calls[0]?.[1]?.headers).toMatchObject({ Authorization: "Bearer token" });
});

it("reports a rejected token", async () => {
  vi.stubGlobal("fetch", vi.fn(async () => new Response(null, { status: 401 })));
  await expect(readAllIncidents("", "bad")).rejects.toMatchObject({ status: 401 });
});

it("rejects an unknown incident kind", async () => {
  const odd = { ...incident, kind: "volcano" };
  vi.stubGlobal("fetch", vi.fn(async () => Response.json({ unread: 0, active: [odd], history: [] })));
  await expect(readIncidents("", new AbortController().signal)).rejects.toBeInstanceOf(ZodError);
});

const kinds = [
  "telemetry_missing",
  "leak",
  "temperature_high",
  "temperature_low",
  "temperature_probe_lost",
  "ph_latched",
  "heater_probe_divergence",
  "heater_sensor_fault",
  "heater_over_temperature",
  "heater_output_fault",
  "circulation_starved",
  "return_held",
  "level_sensors_suspect",
  "expander_unavailable",
  "float_tripped",
  "floats_power_suspect",
  "floats_unavailable",
  "float_sensor_mismatch",
  "barrel_fault",
  "co2_valve_fault",
  "storage_fault",
  "controller_restarted",
  "debug",
] as const;

it("parses every incident kind", async () => {
  const history = kinds.map((kind, id) => ({ ...incident, id, kind }));
  vi.stubGlobal("fetch", vi.fn(async () => Response.json({ unread: 0, active: [], history })));
  const read = await readIncidents("", new AbortController().signal);
  expect(kinds).toHaveLength(23);
  expect(read.history.map((entry) => entry.kind)).toEqual([...kinds]);
});

it("parses an open debug incident with a subject", async () => {
  const open = {
    ...incident,
    ended_at_epoch_s: null,
    end_known: true,
    run_mode: "debug",
    subject: "sump_max",
    kind: "float_tripped",
    severity: "critical",
  };
  vi.stubGlobal("fetch", vi.fn(async () => Response.json({ unread: 1, active: [open], history: [] })));
  const read = await readIncidents("", new AbortController().signal);
  expect(read.active[0]).toMatchObject({
    ended_at_epoch_s: null,
    end_known: true,
    run_mode: "debug",
    subject: "sump_max",
    kind: "float_tripped",
    severity: "critical",
  });
});

it("rejects a failed read", async () => {
  vi.stubGlobal("fetch", vi.fn(async () => new Response(null, { status: 500 })));
  await expect(readIncidents("", new AbortController().signal)).rejects.toThrow(
    "Could not read incidents",
  );
});
