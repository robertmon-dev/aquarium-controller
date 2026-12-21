import { baseUrl, clocks, type Transport } from "@aquarium/api-client";
import { sealingDevice } from "@aquarium/api-client/testing";
import { memoryAdapter } from "@aquarium/i18n/adapter";
import { LocaleProvider } from "@aquarium/i18n/use-locale";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { Co2SettingsPanel } from "./Co2SettingsPanel";

const device = { host: "10.0.0.2", port: 80, token: "tok" };

const settings = {
  open_before_sunrise_min: 60,
  close_before_sunset_min: 60,
  ph_floor: 6.400000095367432,
  ph_trip_s: 60,
};

function json(body: unknown): Response {
  return new Response(JSON.stringify(body), {
    status: 200,
    headers: { "content-type": "application/json" },
  });
}

function renderPanel(patchReply: () => Response = () => json(settings)) {
  const fetchImpl = vi.fn(async (_url: string, init?: RequestInit) =>
    init?.method === "PATCH" ? patchReply() : json(settings),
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
        <Co2SettingsPanel transport={transport} />
      </LocaleProvider>
    </QueryClientProvider>,
  );

  return fetchImpl;
}

const field = (label: string) =>
  screen.getByLabelText(label) as HTMLInputElement;

const patches = (fetchImpl: ReturnType<typeof renderPanel>) =>
  fetchImpl.mock.calls.filter(([, init]) => init?.method === "PATCH");

const loaded = () =>
  waitFor(() => expect(field("pH floor").value).toBe("6.4"));

const saveButton = () =>
  screen.getByRole("button", { name: "save co2 settings" });

const settled = () =>
  act(() => new Promise<void>((resolve) => setTimeout(resolve, 20)));

describe("Co2SettingsPanel", () => {
  it("fills the form with the stored settings, pH without f32 noise", async () => {
    renderPanel();

    await loaded();
    expect(field("open before sunrise (min)").value).toBe("60");
    expect(field("time below the floor (s)").value).toBe("60");
  });

  it("sends only the field that changed", async () => {
    const fetchImpl = renderPanel();
    await loaded();

    fireEvent.change(field("pH floor"), { target: { value: "6,2" } });
    fireEvent.click(screen.getByRole("button", { name: "save co2 settings" }));

    await waitFor(() => expect(patches(fetchImpl)).toHaveLength(1));
    const [url, init] = patches(fetchImpl)[0]!;
    expect(url).toBe("http://10.0.0.2:80/api/co2/settings");
    expect(JSON.parse(String(init?.body))).toEqual({
      open_before_sunrise_min: null,
      close_before_sunset_min: null,
      ph_floor: 6.2,
      ph_trip_s: null,
    });
    expect(
      await screen.findByText("the device accepted the co2 settings"),
    ).toBeTruthy();
  });

  it("keeps an out-of-range pH floor away from the device", async () => {
    const fetchImpl = renderPanel();
    await loaded();

    fireEvent.change(field("pH floor"), { target: { value: "8" } });
    fireEvent.click(screen.getByRole("button", { name: "save co2 settings" }));

    expect(
      await screen.findByText("pH floor must be between 5.5 and 7.5"),
    ).toBeTruthy();
    expect(patches(fetchImpl)).toHaveLength(0);
  });

  it("repeats the reason the device gave for refusing the settings", async () => {
    renderPanel(
      () =>
        new Response("co2 window would be empty in december", { status: 400 }),
    );
    await loaded();

    fireEvent.change(field("close before sunset (min)"), {
      target: { value: "180" },
    });
    fireEvent.click(screen.getByRole("button", { name: "save co2 settings" }));

    expect(
      await screen.findByText("co2 window would be empty in december"),
    ).toBeTruthy();
  });

  it("drops the accepted banner as soon as a field is edited again", async () => {
    renderPanel();
    await loaded();

    fireEvent.change(field("pH floor"), { target: { value: "6,2" } });
    fireEvent.click(saveButton());
    expect(
      await screen.findByText("the device accepted the co2 settings"),
    ).toBeTruthy();

    fireEvent.change(field("time below the floor (s)"), {
      target: { value: "90" },
    });

    await waitFor(() =>
      expect(
        screen.queryByText("the device accepted the co2 settings"),
      ).toBeNull(),
    );
  });

  it("offers nothing to save until a field is edited", async () => {
    const fetchImpl = renderPanel();
    await loaded();

    expect(saveButton()).toHaveProperty("disabled", true);

    fireEvent.click(saveButton());
    await settled();

    expect(patches(fetchImpl)).toHaveLength(0);
  });

  it("sends nothing when the edit leaves every setting as it was", async () => {
    const fetchImpl = renderPanel();
    await loaded();

    fireEvent.change(field("pH floor"), { target: { value: "6,40" } });
    await waitFor(() =>
      expect(saveButton()).toHaveProperty("disabled", false),
    );
    fireEvent.click(saveButton());
    await settled();

    expect(patches(fetchImpl)).toHaveLength(0);
    expect(
      screen.queryByText("the device accepted the co2 settings"),
    ).toBeNull();
  });

  it("does not take scientific or hex notation for a number", async () => {
    const fetchImpl = renderPanel();
    await loaded();

    fireEvent.change(field("time below the floor (s)"), {
      target: { value: "1e2" },
    });
    fireEvent.click(saveButton());

    expect(await screen.findByText("enter a number")).toBeTruthy();
    expect(patches(fetchImpl)).toHaveLength(0);
  });

  it("explains a window the device refused in the user's words", async () => {
    renderPanel(
      () =>
        new Response(
          "the CO2 window must open before it closes in every month",
          { status: 400 },
        ),
    );
    await loaded();

    fireEvent.change(field("close before sunset (min)"), {
      target: { value: "180" },
    });
    fireEvent.click(saveButton());

    expect(
      await screen.findByText(
        "these offsets would leave a month in which the co2 window does not open before it closes",
      ),
    ).toBeTruthy();
    expect(screen.getByText("the co2 settings were not saved")).toBeTruthy();
  });

  it("does not claim the settings were refused when the device did not answer", async () => {
    renderPanel(() => {
      throw new TypeError("Failed to fetch");
    });
    await loaded();

    fireEvent.change(field("pH floor"), { target: { value: "6,2" } });
    fireEvent.click(saveButton());

    expect(await screen.findByText("no connection to the device")).toBeTruthy();
    expect(screen.queryByText("the co2 settings were not saved")).toBeNull();
  });
});
