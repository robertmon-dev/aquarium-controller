import { clocks, STACK_CLOCK_PATH, type FetchImpl } from "@aquarium/api-client";
import { signedStack } from "@aquarium/api-client/testing";
import { memoryAdapter } from "@aquarium/i18n/adapter";
import { LocaleProvider } from "@aquarium/i18n/use-locale";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { ToastContainer } from "react-toastify";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { BrowserPush } from "./BrowserPush";

beforeEach(() => clocks.forget(STACK_CLOCK_PATH));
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

function browser(
  existing: ReturnType<typeof subscription> | null,
  serverKey: string,
  refusal: { subscribe?: Error; status?: number } = {},
  ironVoxToken: string | null = "ivt",
) {
  const fresh = subscription("https://fcm.googleapis.com/new", [4, 5, 6]);
  const pushManager = {
    getSubscription: vi.fn(async () => existing),
    subscribe: vi.fn(async () => {
      if (refusal.subscribe) throw refusal.subscribe;
      return fresh;
    }),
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
  const fetchImpl = vi.fn<FetchImpl>(async (url) =>
    url === "/iron-vox/push/key" ? Response.json(serverKey) : new Response(null, { status: refusal.status ?? 204 }),
  );
  vi.stubGlobal("fetch", signedStack(fetchImpl, "ivt"));
  render(
    <LocaleProvider adapter={memoryAdapter({ stored: "en", system: "en" })}>
      <BrowserPush ironVoxToken={ironVoxToken ?? undefined} available />
      <ToastContainer />
    </LocaleProvider>,
  );
  const writes = () =>
    fetchImpl.mock.calls
      .filter(([, init]) => init?.method)
      .map(([, init]) => [init?.method, JSON.parse(String(init?.body)).endpoint]);
  const signatures = () =>
    fetchImpl.mock.calls
      .filter(([, init]) => init?.method)
      .map(([, init]) => new Headers(init?.headers).get("authorization"));
  return { pushManager, writes, signatures };
}

const checked = (name: string) => screen.getByRole("radio", { name }).getAttribute("aria-checked");
const selection = () => [checked("Enable"), checked("Disable")];

it("selects enable when this browser already has a subscription", async () => {
  browser(subscription("https://fcm.googleapis.com/old", [1, 2, 3]), "AQID");
  await waitFor(() => expect(selection()).toEqual(["true", "false"]));
  expect(screen.queryByRole("alert")).toBeNull();
});

it("keeps a subscription made with the current server key", async () => {
  const { pushManager, writes, signatures } = browser(subscription("https://fcm.googleapis.com/old", [1, 2, 3]), "AQID");
  fireEvent.click(screen.getByRole("radio", { name: "Enable" }));
  await waitFor(() => expect(writes()).toEqual([["PUT", "https://fcm.googleapis.com/old"]]));
  expect(signatures()).toEqual([expect.stringMatching(/^AQ1 /)]);
  expect(pushManager.subscribe).not.toHaveBeenCalled();
  await screen.findByText("This device is registered.");
});

it("replaces a subscription made with another server key", async () => {
  const old = subscription("https://fcm.googleapis.com/old", [9, 9, 9]);
  const { writes } = browser(old, "AQID");
  fireEvent.click(screen.getByRole("radio", { name: "Enable" }));
  await waitFor(() =>
    expect(writes()).toEqual([
      ["DELETE", "https://fcm.googleapis.com/old"],
      ["PUT", "https://fcm.googleapis.com/new"],
    ]),
  );
  expect(old.unsubscribe).toHaveBeenCalled();
});

it("moves the selection and toasts once this browser is unregistered", async () => {
  browser(subscription("https://fcm.googleapis.com/old", [1, 2, 3]), "AQID");
  await waitFor(() => expect(selection()).toEqual(["true", "false"]));
  fireEvent.click(screen.getByRole("radio", { name: "Disable" }));
  await waitFor(() => expect(selection()).toEqual(["false", "true"]));
  await screen.findByText("This device is unregistered.");
});

it("colours enable green and disable red", () => {
  browser(null, "AQID");
  expect(screen.getByRole("radio", { name: "Enable" }).className).toContain("segmented__item--success");
  expect(screen.getByRole("radio", { name: "Disable" }).className).toContain("segmented__item--danger");
});

it("says why the browser refused to subscribe", async () => {
  browser(null, "AQID", { subscribe: new DOMException("Registration failed - push service error", "AbortError") });
  fireEvent.click(screen.getByRole("radio", { name: "Enable" }));
  await screen.findByText("AbortError: Registration failed - push service error");
});

it("says what the stack answered to a failed registration", async () => {
  browser(null, "AQID", { status: 500 });
  fireEvent.click(screen.getByRole("radio", { name: "Enable" }));
  await screen.findByText("NotificationSaveError: Iron Vox returned HTTP 500");
  screen.getByText(/Could not update this subscription/);
});

it("says the Iron Vox token rejected a registration", async () => {
  browser(null, "AQID", {}, "bad");
  fireEvent.click(screen.getByRole("radio", { name: "Enable" }));
  await screen.findByText("Iron Vox rejected the token.");
});

it("cannot change registration without an Iron Vox token", () => {
  browser(subscription("https://fcm.googleapis.com/old", [1, 2, 3]), "AQID", {}, null);
  expect(screen.getByRole("radio", { name: "Disable" }).hasAttribute("disabled")).toBe(true);
});
