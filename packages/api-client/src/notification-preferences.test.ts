import { clocks } from "./clock";
import {
  notificationFailure,
  NotificationSaveError,
  readNotificationPreferences,
  setNotificationPreference,
} from "./notification-preferences";
import { MissingIronVoxTokenError, STACK_CLOCK_PATH } from "./stack-writes";
import { signedStack } from "./testing";
import type { FetchImpl } from "./transport";

beforeEach(() => clocks.forget(STACK_CLOCK_PATH));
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

it("sends only the fields the stack accepts, signed", async () => {
  const change = { kind: "telemetry_missing", channel: "sms", enabled: false } as const;
  const inner = vi.fn<FetchImpl>(async () => Response.json(change));
  vi.stubGlobal("fetch", vi.fn(signedStack(inner, "ivt")));
  await setNotificationPreference("", { ...change, available: true } as never, "ivt");
  const [url, init] = inner.mock.calls[0]!;
  expect([url, init?.method]).toEqual(["/iron-vox/settings/notifications", "PATCH"]);
  expect(JSON.parse(String(init?.body))).toEqual(change);
  expect(new Headers(init?.headers).get("authorization")).toMatch(/^AQ1 /);
});

it("reports a rejected Iron Vox token", async () => {
  const change = { kind: "telemetry_missing", channel: "sms", enabled: false } as const;
  vi.stubGlobal("fetch", vi.fn(signedStack(async () => Response.json(change), "ivt")));
  const saving = setNotificationPreference("", change, "bad");
  await expect(saving).rejects.toBeInstanceOf(NotificationSaveError);
  await expect(saving).rejects.toMatchObject({
    status: 401,
    reason: "unauthorized",
  });
});

it("keeps the reason of a write still stale after the retry", async () => {
  const fetchImpl = vi.fn(async (url: string) =>
    url.endsWith(STACK_CLOCK_PATH)
      ? Response.json({ boot: "0001020304050607", now: 1 })
      : new Response("stale\n", { status: 401 }),
  );
  vi.stubGlobal("fetch", fetchImpl);
  const change = { kind: "telemetry_missing", channel: "sms", enabled: false } as const;
  await expect(setNotificationPreference("", change, "ivt")).rejects.toMatchObject({
    status: 401,
    reason: "stale",
  });
});

it.each([
  [new MissingIronVoxTokenError(), "missingToken"],
  [new NotificationSaveError(401, "unauthorized"), "rejected"],
  [new NotificationSaveError(401, ""), "rejected"],
  [new NotificationSaveError(401, "stale"), "failed"],
  [new NotificationSaveError(500, ""), "failed"],
  [new Error("down"), "failed"],
] as const)("classifies %o as %s", (error, failure) => {
  expect(notificationFailure(error)).toBe(failure);
});

it("refuses to save without an Iron Vox token", async () => {
  const fetchImpl = vi.fn<typeof fetch>();
  vi.stubGlobal("fetch", fetchImpl);
  const change = { kind: "telemetry_missing", channel: "sms", enabled: false } as const;
  await expect(setNotificationPreference("", change, undefined)).rejects.toBeInstanceOf(
    MissingIronVoxTokenError,
  );
  expect(fetchImpl).not.toHaveBeenCalled();
});

it("reads the alarm topics", async () => {
  vi.stubGlobal("fetch", vi.fn(async () =>
    Response.json(["leak", "temperature", "ph_latch", "heaters", "water", "automation", "storage", "restarts", "debug"].map((kind) => ({ kind, channel: "sms", enabled: false, available: true }))),
  ));
  const rows = await readNotificationPreferences("", new AbortController().signal);
  expect(rows.map((row) => row.kind)).toEqual(["leak", "temperature", "ph_latch", "heaters", "water", "automation", "storage", "restarts", "debug"]);
});
