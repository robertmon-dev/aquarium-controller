import { clocks, STACK_CLOCK_PATH } from "@aquarium/api-client";
import { signedStack } from "@aquarium/api-client/testing";
import { memoryAdapter } from "@aquarium/i18n/adapter";
import { LocaleProvider } from "@aquarium/i18n/use-locale";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { NotificationSettings } from "./NotificationSettings";

beforeEach(() => clocks.forget(STACK_CLOCK_PATH));
afterEach(() => vi.unstubAllGlobals());

function panel(ironVoxToken: string | undefined) {
  let missing = true;
  const fetchImpl = vi.fn(async (_url: string, init?: RequestInit) => {
    const row = { kind: "telemetry_missing", channel: "email", enabled: missing, available: true };
    if (init?.method === "PATCH") {
      missing = false;
      return Response.json({ ...row, enabled: missing });
    }
    return Response.json([row, { kind: "telemetry_restored", channel: "email", enabled: true, available: true }]);
  });
  vi.stubGlobal("fetch", signedStack(fetchImpl, "ivt"));
  render(
    <QueryClientProvider client={new QueryClient()}>
      <LocaleProvider adapter={memoryAdapter({ stored: "en", system: "en" })}>
        <NotificationSettings ironVoxToken={ironVoxToken} />
      </LocaleProvider>
    </QueryClientProvider>,
  );
  return fetchImpl;
}

it("saves the selected event and channel with a signed write", async () => {
  const fetchImpl = panel("ivt");
  const missing = await screen.findByLabelText<HTMLInputElement>("No telemetry");
  fireEvent.click(missing);
  const saved = await screen.findByRole("alert");
  expect(saved.textContent).toContain("Notification settings saved.");
  expect(saved.compareDocumentPosition(missing) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
  const call = fetchImpl.mock.calls.find(([, init]) => init?.method === "PATCH");
  expect(call?.[0]).toBe("/iron-vox/settings/notifications");
  expect(new Headers(call?.[1]?.headers).get("authorization")).toMatch(/^AQ1 /);
  expect(JSON.parse(String(call?.[1]?.body))).toEqual({ kind: "telemetry_missing", channel: "email", enabled: false });
  await waitFor(() => expect(missing.checked).toBe(false));
  expect(screen.getByLabelText<HTMLInputElement>("Telemetry restored").checked).toBe(true);
});

it("retains the saved value after a rejected write", async () => {
  panel("bad-token");
  const missing = await screen.findByLabelText<HTMLInputElement>("No telemetry");
  fireEvent.click(missing);
  await screen.findByText("Iron Vox rejected the token.");
  expect(missing.checked).toBe(true);
});

it("shows read-only preferences without an Iron Vox token", async () => {
  const fetchImpl = panel(undefined);
  const missing = await screen.findByLabelText<HTMLInputElement>("No telemetry");
  expect(missing.disabled).toBe(true);
  const note = screen.getByText("Set the Iron Vox token in device settings to change this.");
  expect(note.className).toBe("notification-settings__note");
  expect(fetchImpl.mock.calls.every(([, init]) => !init?.method)).toBe(true);
});

it("greys out a channel that has no worker", async () => {
  vi.stubGlobal("fetch", vi.fn(async () =>
    Response.json([{ kind: "telemetry_missing", channel: "sms", enabled: false, available: false }]),
  ));
  render(
    <QueryClientProvider client={new QueryClient()}>
      <LocaleProvider adapter={memoryAdapter({ stored: "en", system: "en" })}>
        <NotificationSettings ironVoxToken="ivt" />
      </LocaleProvider>
    </QueryClientProvider>,
  );
  const missing = await screen.findByLabelText<HTMLInputElement>("No telemetry");
  expect(missing.disabled).toBe(true);
  screen.getByText("No worker is configured for this channel.");
});
