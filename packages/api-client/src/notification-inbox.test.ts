import { readAllNotifications, readNotificationInbox, setNotificationStatus } from "./notification-inbox";

afterEach(() => vi.unstubAllGlobals());

const entry = { id: 7, created_at_epoch_s: 1_750_000_000, kind: "temperature_high", celsius: 30.5, subject: null, status: "unread" } as const;

it("reads the history of the given stack", async () => {
  const fetchImpl = vi.fn<typeof fetch>(async () => Response.json({ unread: 1, items: [entry] }));
  vi.stubGlobal("fetch", fetchImpl);
  const inbox = await readNotificationInbox("http://stack:8080", new AbortController().signal);
  expect(inbox.items[0]?.kind).toBe("temperature_high");
  expect(fetchImpl.mock.calls[0]?.[0]).toBe("http://stack:8080/iron-vox/notifications");
});

it("changes statuses with the device token", async () => {
  const fetchImpl = vi.fn<typeof fetch>(async () => Response.json({ ...entry, status: "read" }));
  vi.stubGlobal("fetch", fetchImpl);
  await setNotificationStatus("", 7, "read", "token");
  await readAllNotifications("", "token");
  expect(fetchImpl.mock.calls.map(([url, init]) => [url, init?.method, init?.body])).toEqual([
    ["/iron-vox/notifications/7", "PATCH", '{"status":"read"}'],
    ["/iron-vox/notifications/read-all", "POST", undefined],
  ]);
  expect(fetchImpl.mock.calls[0]?.[1]?.headers).toMatchObject({ Authorization: "Bearer token" });
});

it("reports a rejected token", async () => {
  vi.stubGlobal("fetch", vi.fn(async () => new Response(null, { status: 401 })));
  await expect(readAllNotifications("", "bad")).rejects.toMatchObject({ status: 401 });
});

it("reads a device fault with what it is about", async () => {
  const fault = { ...entry, kind: "storage_fault", celsius: null, subject: "heat_rec" };
  vi.stubGlobal("fetch", vi.fn(async () => Response.json({ unread: 1, items: [fault] })));
  const inbox = await readNotificationInbox("", new AbortController().signal);
  expect(inbox.items[0]).toMatchObject({ kind: "storage_fault", subject: "heat_rec" });
});

it("reads the run mode of an entry and defaults it to normal", async () => {
  const debug = { ...entry, id: 8, kind: "debug_reminder", celsius: null, subject: "135", run_mode: "debug" };
  vi.stubGlobal("fetch", vi.fn(async () => Response.json({ unread: 2, items: [debug, entry] })));
  const inbox = await readNotificationInbox("", new AbortController().signal);
  expect(inbox.items.map((item) => item.run_mode)).toEqual(["debug", "normal"]);
  expect(inbox.items[0]).toMatchObject({ kind: "debug_reminder", subject: "135" });
});

it("reads the float notices", async () => {
  const kinds = ["float_tripped", "floats_power_suspect", "floats_unavailable", "float_sensor_mismatch"];
  const items = kinds.map((kind, index) => ({ ...entry, id: 20 + index, kind, celsius: null }));
  vi.stubGlobal("fetch", vi.fn(async () => Response.json({ unread: 4, items })));
  const inbox = await readNotificationInbox("", new AbortController().signal);
  expect(inbox.items.map((item) => item.kind)).toEqual(kinds);
});
