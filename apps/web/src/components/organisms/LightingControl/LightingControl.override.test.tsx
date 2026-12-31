import {
  baseUrl,
  clocks,
  type LightingMetricsDto,
  type LightingOverride,
  type Transport,
} from "@aquarium/api-client";
import { sealingDevice } from "@aquarium/api-client/testing";
import { memoryAdapter } from "@aquarium/i18n/adapter";
import { LocaleProvider } from "@aquarium/i18n/use-locale";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import {
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import { afterEach, expect, it, vi } from "vitest";
import { LightingControl } from "./LightingControl";

vi.mock("./SchedulePreview", () => ({ SchedulePreview: () => null }));

const device = { host: "10.0.0.2", port: 80, token: "tok" };

afterEach(cleanup);

const lighting: LightingMetricsDto = {
  profile: "daylight",
  channels: { red_pct: 40, green_pct: 40, blue_pct: 40, white_pct: 40 },
  override_active: false,
  available: true,
};

function show(running: LightingOverride | null, refusal?: string) {
  const fetchImpl = vi.fn(async (url: string, init?: RequestInit) => {
    if (init?.method === "PUT") {
      if (refusal) return new Response(`${refusal}\n`, { status: 503 });
      return Response.json(JSON.parse(String(init.body)));
    }

    if (url.includes("/api/lighting/override")) {
      return running
        ? Response.json(running)
        : new Response(null, { status: 204 });
    }
    return new Response(null, { status: 404 });
  });
  clocks.forget(baseUrl(device));
  const transport: Transport = {
    device,
    fetchImpl: sealingDevice(fetchImpl, device.token),
  };
  render(
    <QueryClientProvider
      client={
        new QueryClient({ defaultOptions: { queries: { retry: false } } })
      }
    >
      <LocaleProvider adapter={memoryAdapter({ stored: "en", system: "en" })}>
        <LightingControl
          transport={transport}
          lighting={{ ...lighting, override_active: running !== null }}
          sumpLight={{ on: false, expires_in_s: null, available: true }}
        />
      </LocaleProvider>
    </QueryClientProvider>,
  );
  const writes = () =>
    fetchImpl.mock.calls
      .filter(([, init]) => init?.method === "PUT")
      .map(([, init]) => JSON.parse(String(init?.body)));
  return { writes };
}

function durationButton(name: string) {
  const group = screen.getByRole("heading", { name: "duration" }).parentElement;
  if (!group) throw new Error("no duration group");
  return within(group).getByRole("button", { name });
}

const picked = (name: string) =>
  durationButton(name).className.includes("btn--primary");

it("explains inside the override card why the controller refused", async () => {
  show(null, "lighting control is not running");
  fireEvent.click(screen.getByRole("button", { name: "daylight" }));
  const alert = await screen.findByRole("alert");
  expect(alert.textContent).toContain("lighting control is not running");
  expect(alert.closest(".override")?.textContent).toContain(
    "manual channels",
  );
});

it("shows an unlimited override as such and applies a new duration to it at once", async () => {
  const { writes } = show({
    target: { profile: "daylight" },
    expires_in_s: null,
  });
  await waitFor(() => expect(picked("no limit")).toBe(true));
  fireEvent.click(durationButton("1 h"));
  await waitFor(() =>
    expect(writes()).toEqual([
      { target: { profile: "daylight" }, duration_s: 3600 },
    ]),
  );
});
