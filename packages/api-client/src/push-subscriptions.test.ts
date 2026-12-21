import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { clocks } from "./clock";
import { NotificationSaveError } from "./notification-preferences";
import { updatePushSubscription } from "./push-subscriptions";
import { MissingIronVoxTokenError, STACK_CLOCK_PATH } from "./stack-writes";
import { signedStack } from "./testing";
import type { FetchImpl } from "./transport";

const registration = { channel: "mobile_push", token: "ExpoPush[x]" } as const;

beforeEach(() => clocks.forget(`http://stack:8080${STACK_CLOCK_PATH}`));
afterEach(() => vi.unstubAllGlobals());

it("puts and deletes subscriptions with signed writes", async () => {
  const inner = vi.fn<FetchImpl>(async () => new Response(null, { status: 204 }));
  vi.stubGlobal("fetch", vi.fn(signedStack(inner, "ivt")));
  await updatePushSubscription("http://stack:8080", "ivt", registration, "PUT");
  await updatePushSubscription(
    "http://stack:8080",
    "ivt",
    registration,
    "DELETE",
  );
  expect(inner.mock.calls.map(([url, init]) => [url, init?.method])).toEqual([
    ["http://stack:8080/iron-vox/push/subscriptions", "PUT"],
    ["http://stack:8080/iron-vox/push/subscriptions", "DELETE"],
  ]);
  expect(JSON.parse(String(inner.mock.calls[0]?.[1]?.body))).toEqual(
    registration,
  );
});

it("reports a refused subscription", async () => {
  vi.stubGlobal(
    "fetch",
    vi.fn(signedStack(async () => new Response(null, { status: 204 }), "ivt")),
  );
  const subscribing = updatePushSubscription(
    "http://stack:8080",
    "bad",
    registration,
    "PUT",
  );
  await expect(subscribing).rejects.toBeInstanceOf(NotificationSaveError);
  await expect(subscribing).rejects.toMatchObject({
    status: 401,
    reason: "unauthorized",
  });
});

it("refuses to subscribe without an Iron Vox token", async () => {
  const fetchImpl = vi.fn<typeof fetch>();
  vi.stubGlobal("fetch", fetchImpl);
  await expect(
    updatePushSubscription("http://stack:8080", undefined, registration, "PUT"),
  ).rejects.toBeInstanceOf(MissingIronVoxTokenError);
  expect(fetchImpl).not.toHaveBeenCalled();
});
