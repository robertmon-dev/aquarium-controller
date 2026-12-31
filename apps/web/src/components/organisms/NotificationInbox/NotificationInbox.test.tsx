import { clocks, STACK_CLOCK_PATH, type IncidentDto } from "@aquarium/api-client";
import { signedStack } from "@aquarium/api-client/testing";
import { memoryAdapter } from "@aquarium/i18n/adapter";
import { LocaleProvider } from "@aquarium/i18n/use-locale";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { MemoryRouter, Route, Routes } from "react-router-dom";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { NotificationInbox } from "./NotificationInbox";

const mode = vi.hoisted(() => ({ debug: false }));

vi.mock("@/providers/AppProviders", () => ({ useDevice: () => ({ transport: null }) }));
vi.mock("@aquarium/view-model", async (original) => ({
  ...(await original<typeof import("@aquarium/view-model")>()),
  useDebugMode: () => mode.debug,
}));

beforeEach(() => clocks.forget(STACK_CLOCK_PATH));
afterEach(() => {
  mode.debug = false;
  cleanup();
  vi.unstubAllGlobals();
});

const now = Math.floor(Date.now() / 1000);

function incident(overrides: Partial<IncidentDto>): IncidentDto {
  return {
    id: 1,
    kind: "telemetry_missing",
    subject: null,
    severity: "warning",
    run_mode: "normal",
    started_at_epoch_s: now - 6 * 60,
    ended_at_epoch_s: null,
    end_known: true,
    peak_celsius: null,
    last_reading_at_epoch_s: null,
    last_celsius: null,
    status: "unread",
    ...overrides,
  };
}

function renderInbox(
  body: unknown,
  reply?: (init?: RequestInit) => unknown,
  writeStatus = 200,
  ironVoxToken: string | null = "ivt",
) {
  const fetchImpl = vi.fn(async (_url: string, init?: RequestInit) =>
    init?.method
      ? Response.json(reply?.(init), { status: writeStatus })
      : Response.json(body),
  );
  vi.stubGlobal("fetch", signedStack(fetchImpl, "ivt"));
  render(
    <QueryClientProvider client={new QueryClient()}>
      <LocaleProvider adapter={memoryAdapter({ stored: "en", system: "en" })}>
        <MemoryRouter initialEntries={["/notifications"]}>
          <Routes>
            <Route path="/notifications" element={<NotificationInbox ironVoxToken={ironVoxToken ?? undefined} />} />
            <Route path="/settings" element={<p>settings screen</p>} />
          </Routes>
        </MemoryRouter>
      </LocaleProvider>
    </QueryClientProvider>,
  );
  return fetchImpl;
}

it("shows how long an active incident lasts and opens its diagnostics", async () => {
  renderInbox({ unread: 1, active: [incident({})], history: [] });
  const active = await screen.findByRole("region", { name: "active" });
  expect(within(active).getByText("No telemetry")).toBeTruthy();
  expect(within(active).getByText("for 6 min")).toBeTruthy();
  fireEvent.click(within(active).getByRole("button", { name: "Diagnostics" }));
  expect(await screen.findByText("settings screen")).toBeTruthy();
});

it("says when nothing is active", async () => {
  renderInbox({ unread: 0, active: [], history: [] });
  expect(await screen.findByText("No active problems.")).toBeTruthy();
});

it("filters the history and marks an incident as read with an icon button", async () => {
  const ended = (id: number, severity: IncidentDto["severity"], kind: IncidentDto["kind"]) =>
    incident({ id, severity, kind, ended_at_epoch_s: now - 60 });
  const fetchImpl = renderInbox(
    {
      unread: 2,
      active: [],
      history: [ended(2, "critical", "leak"), ended(3, "warning", "return_held")],
    },
    () => ended(2, "critical", "leak"),
  );
  const history = await screen.findByRole("region", { name: "history" });
  expect(within(history).getByText("Leak")).toBeTruthy();
  fireEvent.click(within(history).getByRole("radio", { name: "critical" }));
  expect(within(history).queryByText("Return pump held off")).toBeNull();
  fireEvent.click(within(history).getAllByRole("button", { name: "Mark as read" })[0]!);
  const write = await vi.waitFor(() => {
    const call = fetchImpl.mock.calls.find(([, init]) => init?.method === "PATCH");
    if (!call) throw new Error("no write yet");
    return call;
  });
  expect(write[0]).toBe("/iron-vox/incidents/2");
});

const endedLeak = () => incident({ id: 2, severity: "critical", kind: "leak", ended_at_epoch_s: now - 60 });
const historyOnly = { unread: 1, active: [], history: [endedLeak()] };

async function writeCall(fetchImpl: ReturnType<typeof renderInbox>) {
  return vi.waitFor(() => {
    const call = fetchImpl.mock.calls.find(([, init]) => init?.method === "PATCH");
    if (!call) throw new Error("no write yet");
    return call;
  });
}

it("sends the read status", async () => {
  const fetchImpl = renderInbox(historyOnly, endedLeak);
  fireEvent.click(await screen.findByRole("button", { name: "Mark as read" }));
  expect((await writeCall(fetchImpl))[1]?.body).toBe(JSON.stringify({ status: "read" }));
});

it("sends the archived status", async () => {
  const fetchImpl = renderInbox(historyOnly, endedLeak);
  fireEvent.click(await screen.findByRole("button", { name: "Archive" }));
  expect((await writeCall(fetchImpl))[1]?.body).toBe(JSON.stringify({ status: "archived" }));
});

it("offers no archive action for an active incident", async () => {
  renderInbox({ unread: 1, active: [incident({})], history: [] });
  const active = await screen.findByRole("region", { name: "active" });
  expect(within(active).queryByRole("button", { name: "Archive" })).toBeNull();
});

it("signs incident writes", async () => {
  const fetchImpl = renderInbox(historyOnly, endedLeak);
  fireEvent.click(await screen.findByRole("button", { name: "Archive" }));
  const [, init] = await writeCall(fetchImpl);
  expect(new Headers(init?.headers).get("authorization")).toMatch(/^AQ1 /);
});

it("says the token was rejected after a 401", async () => {
  renderInbox(historyOnly, () => ({}), 200, "bad");
  fireEvent.click(await screen.findByRole("button", { name: "Archive" }));
  expect(await screen.findByText("Iron Vox rejected the token.")).toBeTruthy();
});

it("asks for the Iron Vox token instead of writing without it", async () => {
  const fetchImpl = renderInbox(historyOnly, endedLeak, 200, null);
  const archive = await screen.findByRole<HTMLButtonElement>("button", { name: "Archive" });
  expect(archive.disabled).toBe(true);
  const note = screen.getByText("Set the Iron Vox token in device settings to change this.");
  expect(note.className).toBe("incidents__note");
  expect(fetchImpl.mock.calls.every(([, init]) => !init?.method)).toBe(true);
});

it("does not blame the token for a write that stays stale", async () => {
  vi.stubGlobal("fetch", vi.fn(async (url: string, init?: RequestInit) => {
    if (url.endsWith(STACK_CLOCK_PATH)) return Response.json({ boot: "0001020304050607", now: 1 });
    if (init?.method) return new Response("stale\n", { status: 401 });
    return Response.json(historyOnly);
  }));
  render(
    <QueryClientProvider client={new QueryClient()}>
      <LocaleProvider adapter={memoryAdapter({ stored: "en", system: "en" })}>
        <MemoryRouter>
          <NotificationInbox ironVoxToken="ivt" />
        </MemoryRouter>
      </LocaleProvider>
    </QueryClientProvider>,
  );
  fireEvent.click(await screen.findByRole("button", { name: "Archive" }));
  expect(await screen.findByText("Could not update the notification.")).toBeTruthy();
  expect(screen.queryByText("Iron Vox rejected the token.")).toBeNull();
});

it("says the update failed after a server error", async () => {
  renderInbox(historyOnly, () => ({}), 500);
  fireEvent.click(await screen.findByRole("button", { name: "Archive" }));
  expect(await screen.findByText("Could not update the notification.")).toBeTruthy();
});

const endedDebug = () =>
  incident({ id: 4, severity: "info", kind: "debug", ended_at_epoch_s: now - 60 });

it("hides diagnostics for a debug incident while the device is not in debug", async () => {
  renderInbox({ unread: 1, active: [], history: [endedDebug()] });
  await screen.findByRole("button", { name: "Archive" });
  expect(screen.queryByRole("button", { name: "Diagnostics" })).toBeNull();
});

it("offers diagnostics for a debug incident while the device is in debug", async () => {
  mode.debug = true;
  renderInbox({ unread: 1, active: [], history: [endedDebug()] });
  expect(await screen.findByRole("button", { name: "Diagnostics" })).toBeTruthy();
});
