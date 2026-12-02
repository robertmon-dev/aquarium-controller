import { memoryAdapter } from "@aquarium/i18n/adapter";
import { LocaleProvider } from "@aquarium/i18n/use-locale";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, expect, it, vi } from "vitest";
import { BrowserPush } from "./BrowserPush";

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

function subscription(endpoint: string, key: number[]) {
  return {
    endpoint,
    options: { applicationServerKey: new Uint8Array(key).buffer },
    toJSON: () => ({ keys: { p256dh: "p", auth: "a" } }),
    unsubscribe: vi.fn(async () => true),
  };
}

function browser(existing: ReturnType<typeof subscription> | null, serverKey: string) {
  const fresh = subscription("https://fcm.googleapis.com/new", [4, 5, 6]);
  const pushManager = {
    getSubscription: vi.fn(async () => existing),
    subscribe: vi.fn(async () => fresh),
  };
  const registration = { pushManager };
  vi.stubGlobal("isSecureContext", true);
  vi.stubGlobal("PushManager", class {});
  vi.stubGlobal("Notification", { requestPermission: async () => "granted" });
  vi.stubGlobal("navigator", {
    serviceWorker: {
      register: async () => registration,
      ready: Promise.resolve(registration),
      getRegistration: async () => registration,
    },
  });
  const fetchImpl = vi.fn<typeof fetch>(async (url) =>
    url === "/iron-vox/push/key" ? Response.json(serverKey) : new Response(null, { status: 204 }),
  );
  vi.stubGlobal("fetch", fetchImpl);
  render(
    <LocaleProvider adapter={memoryAdapter({ stored: "en", system: "en" })}>
      <BrowserPush token="token" available />
    </LocaleProvider>,
  );
  const writes = () =>
    fetchImpl.mock.calls
      .filter(([, init]) => init?.method)
      .map(([, init]) => [init?.method, JSON.parse(String(init?.body)).endpoint]);
  return { pushManager, writes };
}

it("says when this browser already has a subscription", async () => {
  browser(subscription("https://fcm.googleapis.com/old", [1, 2, 3]), "AQID");
  await screen.findByText("This browser already has a push subscription.");
});

it("keeps a subscription made with the current server key", async () => {
  const { pushManager, writes } = browser(subscription("https://fcm.googleapis.com/old", [1, 2, 3]), "AQID");
  fireEvent.click(screen.getByText("Enable on this browser"));
  await screen.findByText("This device is registered.");
  expect(pushManager.subscribe).not.toHaveBeenCalled();
  expect(writes()).toEqual([["PUT", "https://fcm.googleapis.com/old"]]);
});

it("replaces a subscription made with another server key", async () => {
  const old = subscription("https://fcm.googleapis.com/old", [9, 9, 9]);
  const { writes } = browser(old, "AQID");
  fireEvent.click(screen.getByText("Enable on this browser"));
  await screen.findByText("This device is registered.");
  expect(old.unsubscribe).toHaveBeenCalled();
  expect(writes()).toEqual([
    ["DELETE", "https://fcm.googleapis.com/old"],
    ["PUT", "https://fcm.googleapis.com/new"],
  ]);
});
