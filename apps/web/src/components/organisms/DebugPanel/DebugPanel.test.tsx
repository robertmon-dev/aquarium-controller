import {
  baseUrl,
  clocks,
  type DebugStateDto,
  type Transport,
} from "@aquarium/api-client";
import { sealingDevice } from "@aquarium/api-client/testing";
import { memoryAdapter } from "@aquarium/i18n/adapter";
import { LocaleProvider } from "@aquarium/i18n/use-locale";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { DebugPanel } from "./DebugPanel";

const device = { host: "10.0.0.2", port: 80, token: "tok" };

const state: DebugStateDto = {
  interlocks: {
    enabled: true,
    blocked: [{ group: "pumps", id: "return", reason: "sump_low" }],
  },
  outputs: [
    { group: "pumps", id: "return", on: false, duty_percent: null, remaining_s: null, fault: null },
    { group: "pumps", id: "uv", on: false, duty_percent: null, remaining_s: null, fault: null },
    { group: "heaters", id: "tank", on: true, duty_percent: null, remaining_s: 125, fault: null },
    { group: "heaters", id: "sump", on: false, duty_percent: null, remaining_s: null, fault: "relay stuck" },
    { group: "rgbw", id: "red", on: false, duty_percent: 0, remaining_s: null, fault: null },
    { group: "co2", id: "valve", on: false, duty_percent: null, remaining_s: null, fault: null },
  ],
};

type Reply = (url: string, init?: RequestInit) => Promise<Response> | undefined;

const json = (body: unknown, status = 200) =>
  new Response(JSON.stringify(body), {
    status,
    headers: { "content-type": "application/json" },
  });

function renderPanel(body: DebugStateDto = state, reply?: Reply) {
  const fetchImpl = vi.fn<Transport["fetchImpl"]>(
    (url, init) => reply?.(url, init) ?? Promise.resolve(json(body)),
  );
  clocks.forget(baseUrl(device));
  const transport: Transport = {
    device,
    fetchImpl: sealingDevice(fetchImpl, device.token),
  };
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });

  render(
    <QueryClientProvider client={client}>
      <LocaleProvider adapter={memoryAdapter({ stored: "en", system: "en" })}>
        <DebugPanel transport={transport} />
      </LocaleProvider>
    </QueryClientProvider>,
  );

  return fetchImpl;
}

const segment = async (group: string, option: string) =>
  within(await screen.findByRole("radiogroup", { name: group })).getByRole("radio", {
    name: option,
  });

const callsTo = (fetchImpl: ReturnType<typeof renderPanel>, path: string) =>
  fetchImpl.mock.calls.filter(([url]) => url.endsWith(path));

describe("DebugPanel", () => {
  it("greys out a blocked output and says why", async () => {
    renderPanel();

    expect(await segment("return pump", "on")).toHaveProperty("disabled", true);
    expect(screen.getByText("sump low")).toBeTruthy();
  });

  it("counts down to auto-off on a running output", async () => {
    renderPanel();

    expect(await screen.findByText(/^switches off in 2m 0\ds$/)).toBeTruthy();
  });

  it("shows a fault next to its output", async () => {
    renderPanel();

    expect(
      await screen.findByText("output error: relay stuck"),
    ).toBeTruthy();
  });

  it("switches an output on with a PUT on its own path", async () => {
    const fetchImpl = renderPanel();

    fireEvent.click(await segment("UV lamp", "on"));

    await waitFor(() =>
      expect(callsTo(fetchImpl, "/api/debug/pumps/uv")).toHaveLength(1),
    );
    const [, init] = callsTo(fetchImpl, "/api/debug/pumps/uv")[0]!;
    expect(init?.method).toBe("PUT");
    expect(JSON.parse(String(init?.body))).toEqual({ on: true, duration_s: null });
  });

  it("shows the CO2 section and switches the valve on its own path", async () => {
    const fetchImpl = renderPanel();

    expect(await screen.findByText("CO2")).toBeTruthy();
    fireEvent.click(await segment("CO2 valve", "on"));

    await waitFor(() =>
      expect(callsTo(fetchImpl, "/api/debug/co2")).toHaveLength(1),
    );
    const [, init] = callsTo(fetchImpl, "/api/debug/co2")[0]!;
    expect(init?.method).toBe("PUT");
    expect(JSON.parse(String(init?.body))).toEqual({ on: true, duration_s: null });
  });

  it("switches everything off", async () => {
    const fetchImpl = renderPanel();

    fireEvent.click(
      await screen.findByRole("button", { name: "switch everything off" }),
    );

    await waitFor(() =>
      expect(callsTo(fetchImpl, "/api/debug/all-off")).toHaveLength(1),
    );
  });

  it("asks before disabling the interlocks", async () => {
    const fetchImpl = renderPanel();

    fireEvent.click(await segment("interlocks", "interlocks off"));
    expect(callsTo(fetchImpl, "/api/debug/interlocks")).toHaveLength(0);

    fireEvent.click(await screen.findByRole("button", { name: "disable anyway" }));

    await waitFor(() =>
      expect(callsTo(fetchImpl, "/api/debug/interlocks")).toHaveLength(1),
    );
    const [, init] = callsTo(fetchImpl, "/api/debug/interlocks")[0]!;
    expect(JSON.parse(String(init?.body))).toEqual({ enabled: false });
  });

  it("sends nothing when the interlock dialog is cancelled", async () => {
    const fetchImpl = renderPanel();

    fireEvent.click(await segment("interlocks", "interlocks off"));
    fireEvent.click(await screen.findByRole("button", { name: "cancel" }));

    await waitFor(() =>
      expect(screen.queryByRole("button", { name: "disable anyway" })).toBeNull(),
    );
    expect(callsTo(fetchImpl, "/api/debug/interlocks")).toHaveLength(0);
  });

  it("warns while the interlocks are off", async () => {
    renderPanel({ ...state, interlocks: { enabled: false, blocked: [] } });

    expect(await screen.findByText("interlocks are off")).toBeTruthy();
    expect((await segment("interlocks", "interlocks off")).getAttribute("aria-checked")).toBe(
      "true",
    );
  });

  it("sends an RGBW level once the slider is released", async () => {
    const fetchImpl = renderPanel();

    const slider = await screen.findByRole("slider", { name: "red" });
    fireEvent.change(slider, { target: { value: "55" } });
    expect(callsTo(fetchImpl, "/api/debug/rgbw/red")).toHaveLength(0);

    fireEvent.pointerUp(slider);
    fireEvent.blur(slider);

    await waitFor(() =>
      expect(callsTo(fetchImpl, "/api/debug/rgbw/red")).toHaveLength(1),
    );
    const [, init] = callsTo(fetchImpl, "/api/debug/rgbw/red")[0]!;
    expect(JSON.parse(String(init?.body))).toEqual({
      duty_percent: 55,
      duration_s: null,
    });
  });

  it("sends an RGBW level on key-up", async () => {
    const fetchImpl = renderPanel();

    const slider = await screen.findByRole("slider", { name: "red" });
    fireEvent.change(slider, { target: { value: "1" } });
    fireEvent.keyUp(slider, { key: "ArrowRight" });

    await waitFor(() =>
      expect(callsTo(fetchImpl, "/api/debug/rgbw/red")).toHaveLength(1),
    );
  });

  it("sends nothing when the slider lands back on the device value", async () => {
    const fetchImpl = renderPanel();

    const slider = await screen.findByRole("slider", { name: "red" });
    fireEvent.change(slider, { target: { value: "0" } });
    fireEvent.pointerUp(slider);
    fireEvent.blur(slider);

    await new Promise((resolve) => setTimeout(resolve, 50));
    expect(callsTo(fetchImpl, "/api/debug/rgbw/red")).toHaveLength(0);
  });

  it("holds the released level until the device answers", async () => {
    let answer: (response: Response) => void = () => undefined;
    const lit: DebugStateDto = {
      ...state,
      outputs: state.outputs.map((output) =>
        output.id === "red" ? { ...output, on: true, duty_percent: 55 } : output,
      ),
    };
    renderPanel(state, (url) =>
      url.endsWith("/api/debug/rgbw/red")
        ? new Promise((resolve) => (answer = resolve))
        : undefined,
    );

    const slider = await screen.findByRole("slider", { name: "red" });
    fireEvent.change(slider, { target: { value: "55" } });
    fireEvent.pointerUp(slider);

    await waitFor(() => expect(slider).toHaveProperty("disabled", true));
    expect(slider).toHaveProperty("value", "55");

    answer(json(lit));

    await waitFor(() => expect(slider).toHaveProperty("disabled", false));
    expect(slider).toHaveProperty("value", "55");
  });

  it("returns the slider to the device value when the level is refused", async () => {
    renderPanel(state, (url) =>
      url.endsWith("/api/debug/rgbw/red")
        ? Promise.resolve(new Response("leak", { status: 409 }))
        : undefined,
    );

    const slider = await screen.findByRole("slider", { name: "red" });
    fireEvent.change(slider, { target: { value: "55" } });
    fireEvent.pointerUp(slider);

    expect(await screen.findByText("the device refused that")).toBeTruthy();
    expect(slider).toHaveProperty("value", "0");
  });

  it("links a blocked output to its reason", async () => {
    renderPanel();

    const group = await screen.findByRole("radiogroup", { name: "return pump" });
    const reason = screen.getByText("sump low");
    expect(group.getAttribute("aria-describedby")).toBe(reason.id);
  });
});
