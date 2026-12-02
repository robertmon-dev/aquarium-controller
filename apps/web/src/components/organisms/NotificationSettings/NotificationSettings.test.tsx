import { memoryAdapter } from "@aquarium/i18n/adapter";
import { LocaleProvider } from "@aquarium/i18n/use-locale";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, expect, it, vi } from "vitest";
import { NotificationSettings } from "./NotificationSettings";

afterEach(() => vi.unstubAllGlobals());

function panel(token: string, reject = false) {
  let missing = true;
  const fetchImpl = vi.fn(async (_url: string, init?: RequestInit) => {
    const row = { kind: "telemetry_missing", channel: "email", enabled: missing, available: true };
    if (init?.method === "PATCH") {
      if (reject) return new Response(null, { status: 401 });
      missing = false;
      return Response.json({ ...row, enabled: missing });
    }
    return Response.json([row, { kind: "telemetry_restored", channel: "email", enabled: true, available: true }]);
  });
  vi.stubGlobal("fetch", fetchImpl);
  render(
    <QueryClientProvider client={new QueryClient()}>
      <LocaleProvider adapter={memoryAdapter({ stored: "en", system: "en" })}>
        <NotificationSettings token={token} />
      </LocaleProvider>
    </QueryClientProvider>,
  );
  return fetchImpl;
}

it("saves the selected event and channel with the device token", async () => {
  const fetchImpl = panel("token");
  const missing = await screen.findByLabelText<HTMLInputElement>("No telemetry");
  fireEvent.click(missing);
  const saved = await screen.findByRole("alert");
  expect(saved.textContent).toContain("Notification settings saved.");
  expect(saved.compareDocumentPosition(missing) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
  const call = fetchImpl.mock.calls.find(([, init]) => init?.method === "PATCH");
  expect(call?.[0]).toBe("/iron-vox/settings/notifications");
  expect(call?.[1]?.headers).toMatchObject({ Authorization: "Bearer token" });
  expect(JSON.parse(String(call?.[1]?.body))).toEqual({ kind: "telemetry_missing", channel: "email", enabled: false });
  await waitFor(() => expect(missing.checked).toBe(false));
  expect(screen.getByLabelText<HTMLInputElement>("Telemetry restored").checked).toBe(true);
});

it("retains the saved value after a rejected write", async () => {
  panel("bad-token", true);
  const missing = await screen.findByLabelText<HTMLInputElement>("No telemetry");
  fireEvent.click(missing);
  await screen.findByText("The stack rejected the device token.");
  expect(missing.checked).toBe(true);
});

it("shows read-only preferences without a configured device", async () => {
  panel("");
  const missing = await screen.findByLabelText<HTMLInputElement>("No telemetry");
  expect(missing.disabled).toBe(true);
});

it("greys out a channel that has no worker", async () => {
  vi.stubGlobal("fetch", vi.fn(async () =>
    Response.json([{ kind: "telemetry_missing", channel: "sms", enabled: false, available: false }]),
  ));
  render(
    <QueryClientProvider client={new QueryClient()}>
      <LocaleProvider adapter={memoryAdapter({ stored: "en", system: "en" })}>
        <NotificationSettings token="token" />
      </LocaleProvider>
    </QueryClientProvider>,
  );
  const missing = await screen.findByLabelText<HTMLInputElement>("No telemetry");
  expect(missing.disabled).toBe(true);
  screen.getByText("No worker is configured for this channel.");
});
