import { readNotificationPreferences, setNotificationPreference } from "./notification-preferences";

afterEach(() => vi.unstubAllGlobals());

it("reads availability from the given stack", async () => {
  const fetchImpl = vi.fn(async () =>
    Response.json([{ kind: "telemetry_missing", channel: "sms", enabled: true, available: false }]),
  );
  vi.stubGlobal("fetch", fetchImpl);
  const rows = await readNotificationPreferences("http://stack:8080", new AbortController().signal);
  expect(rows[0]?.available).toBe(false);
  expect(fetchImpl).toHaveBeenCalledWith("http://stack:8080/iron-vox/settings/notifications", expect.anything());
});

it("sends only the fields the stack accepts", async () => {
  const change = { kind: "telemetry_missing", channel: "sms", enabled: false } as const;
  const fetchImpl = vi.fn<typeof fetch>(async () => Response.json(change));
  vi.stubGlobal("fetch", fetchImpl);
  await setNotificationPreference("", { ...change, available: true } as never, "token");
  expect(JSON.parse(String(fetchImpl.mock.calls[0]?.[1]?.body))).toEqual(change);
});

it("reads the alarm topics", async () => {
  vi.stubGlobal("fetch", vi.fn(async () =>
    Response.json(["leak", "temperature", "ph_latch", "heaters", "water", "automation", "storage", "restarts", "debug"].map((kind) => ({ kind, channel: "sms", enabled: false, available: true }))),
  ));
  const rows = await readNotificationPreferences("", new AbortController().signal);
  expect(rows.map((row) => row.kind)).toEqual(["leak", "temperature", "ph_latch", "heaters", "water", "automation", "storage", "restarts", "debug"]);
});
