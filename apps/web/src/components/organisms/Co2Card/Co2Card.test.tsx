import {
  baseUrl,
  clocks,
  type Co2MetricsDto,
  type Co2StatusDto,
  type Transport,
} from "@aquarium/api-client";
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
import { afterEach, describe, expect, it, vi } from "vitest";
import { Co2Card } from "./Co2Card";

const endpoint = { host: "10.0.0.2", port: 80, token: "tok" };

const metrics: Co2MetricsDto = {
  solenoid_open: false,
  current_ph: 6.85,
  ph_electrode_health: 0.94,
  reason: "outside_window",
  mode: "auto",
  manual_lock: false,
  ph_latched: false,
  available: true,
};

const status: Co2StatusDto = {
  open: false,
  reason: "outside_window",
  mode: "auto",
  override_expires_in_s: null,
  manual_lock: false,
  ph_latch: null,
  lockout_unsaved: false,
  window: { opens_at_min: 330, closes_at_min: 915 },
  fault: null,
};

type Reply = (url: string, init?: RequestInit) => Response | undefined;

function json(body: unknown): Response {
  return new Response(JSON.stringify(body), {
    status: 200,
    headers: { "content-type": "application/json" },
  });
}

function renderCard(
  snapshot: Co2MetricsDto,
  device: Co2StatusDto,
  reply: Reply = () => undefined,
) {
  let current = device;

  const fetchImpl = vi.fn((url: string, init?: RequestInit) => {
    const custom = reply(url, init);
    if (custom) return Promise.resolve(custom);

    const method = init?.method ?? "GET";

    if (url.endsWith("/api/co2/override") && method === "PUT") {
      const body = JSON.parse(String(init?.body)) as {
        state: "on" | "off";
        duration_s: number;
      };
      const on = body.state === "on";
      current = {
        ...current,
        open: on,
        reason: on ? null : "manual_off",
        mode: on ? "manual_on" : "manual_off",
        override_expires_in_s: body.duration_s,
      };
      return Promise.resolve(json(current));
    }

    if (url.endsWith("/api/co2/lock")) {
      const body = JSON.parse(String(init?.body)) as { locked: boolean };
      current = {
        ...current,
        open: false,
        manual_lock: body.locked,
        reason: body.locked ? "manual_lock" : device.reason,
      };
      return Promise.resolve(json(current));
    }

    if (url.endsWith("/api/co2/ph-latch")) {
      current = { ...current, ph_latch: null, reason: "outside_window" };
      return Promise.resolve(json(current));
    }

    return Promise.resolve(json(current));
  });

  clocks.forget(baseUrl(endpoint));
  const transport: Transport = {
    device: endpoint,
    fetchImpl: sealingDevice(fetchImpl, endpoint.token),
  };
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  const adapter = memoryAdapter({ stored: "en", system: "en" });

  const tree = (frame: Co2MetricsDto) => (
    <QueryClientProvider client={client}>
      <LocaleProvider adapter={adapter}>
        <Co2Card transport={transport} metrics={frame} />
      </LocaleProvider>
    </QueryClientProvider>
  );

  const { rerender } = render(tree(snapshot));

  return {
    fetchImpl,
    frame: (next: Co2MetricsDto) => rerender(tree(next)),
  };
}

const callsTo = (
  fetchImpl: ReturnType<typeof renderCard>["fetchImpl"],
  path: string,
  method: string,
) =>
  fetchImpl.mock.calls.filter(
    ([url, init]) => url.endsWith(path) && (init?.method ?? "GET") === method,
  );

const latched: Co2MetricsDto = {
  ...metrics,
  reason: "ph_low",
  ph_latched: true,
};

const latchedStatus: Co2StatusDto = {
  ...status,
  reason: "ph_low",
  ph_latch: { tripped_at_epoch_s: null, ph: 6.31 },
};

const heldOpen: Co2MetricsDto = {
  ...metrics,
  solenoid_open: true,
  reason: null,
  mode: "manual_on",
};

const countdown = () =>
  screen.getByText(/back to the cycle in/).textContent ?? "";

describe("Co2Card", () => {
  afterEach(() => {
    vi.useRealTimers();
  });

  it("says why the valve is closed and will not hold it open past a blocker", async () => {
    renderCard(
      { ...metrics, reason: "return_off" },
      { ...status, reason: "return_off" },
    );

    expect(await screen.findByText("return pump off")).toBeTruthy();
    await waitFor(() =>
      expect(
        screen.getByRole("button", { name: "hold open" }),
      ).toHaveProperty("disabled", true),
    );
    expect(
      screen.getByRole("button", { name: "hold closed" }),
    ).toHaveProperty("disabled", false);
  });

  it("shows today's window once the status arrives", async () => {
    renderCard(metrics, status);

    expect(await screen.findByText("05:30–15:15")).toBeTruthy();
  });

  it("holds the valve open for the chosen time", async () => {
    const { fetchImpl, frame } = renderCard(metrics, status);
    await screen.findByText("05:30–15:15");

    fireEvent.click(screen.getByRole("button", { name: "4 h" }));
    fireEvent.click(screen.getByRole("button", { name: "hold open" }));

    await waitFor(() =>
      expect(callsTo(fetchImpl, "/api/co2/override", "PUT")).toHaveLength(1),
    );
    const [, init] = callsTo(fetchImpl, "/api/co2/override", "PUT")[0]!;
    expect(JSON.parse(String(init?.body))).toEqual({
      state: "on",
      duration_s: 14_400,
    });

    frame({
      ...metrics,
      solenoid_open: true,
      reason: null,
      mode: "manual_on",
    });

    expect(await screen.findByText(/back to the cycle in/)).toBeTruthy();
    expect(
      screen.getByRole("button", { name: "back to the cycle" }),
    ).toBeTruthy();
    expect(screen.getByText("held open")).toBeTruthy();
  });

  it("locks co2 by hand and shows the lock once telemetry reports it", async () => {
    const { fetchImpl, frame } = renderCard(metrics, status);
    await screen.findByText("05:30–15:15");

    fireEvent.click(screen.getByRole("button", { name: "lock co2" }));

    await waitFor(() =>
      expect(callsTo(fetchImpl, "/api/co2/lock", "PUT")).toHaveLength(1),
    );
    const [, init] = callsTo(fetchImpl, "/api/co2/lock", "PUT")[0]!;
    expect(JSON.parse(String(init?.body))).toEqual({ locked: true });
    expect(screen.getByRole("button", { name: "lock co2" })).toBeTruthy();

    frame({ ...metrics, reason: "manual_lock", manual_lock: true });

    expect(
      await screen.findByRole("button", { name: "unlock co2" }),
    ).toBeTruthy();
    expect(screen.getByText("locked by hand")).toBeTruthy();
  });

  it("asks before clearing the pH latch", async () => {
    const { fetchImpl } = renderCard(latched, latchedStatus);

    expect(await screen.findByText(/pH fell to 6\.31/)).toBeTruthy();

    fireEvent.click(screen.getByRole("button", { name: "clear" }));
    expect(callsTo(fetchImpl, "/api/co2/ph-latch", "DELETE")).toHaveLength(0);

    fireEvent.click(
      await screen.findByRole("button", { name: "clear the latch" }),
    );

    await waitFor(() =>
      expect(callsTo(fetchImpl, "/api/co2/ph-latch", "DELETE")).toHaveLength(
        1,
      ),
    );
  });

  it("names the reason the device refused to clear the latch", async () => {
    renderCard(latched, latchedStatus, (url, init) =>
      url.endsWith("/api/co2/ph-latch") && init?.method === "DELETE"
        ? new Response("ph_low", { status: 409 })
        : undefined,
    );

    await screen.findByText(/pH fell to 6\.31/);
    fireEvent.click(screen.getByRole("button", { name: "clear" }));
    fireEvent.click(
      await screen.findByRole("button", { name: "clear the latch" }),
    );

    expect(
      await screen.findByText("refused: pH below the floor"),
    ).toBeTruthy();
  });

  it("greys everything out while the co2 loop is not running", async () => {
    const { fetchImpl } = renderCard(
      { ...metrics, available: false, reason: null },
      status,
    );

    expect(
      await screen.findByText("co2 control is not running"),
    ).toBeTruthy();
    for (const name of ["hold open", "hold closed", "lock co2"]) {
      expect(screen.getByRole("button", { name })).toHaveProperty(
        "disabled",
        true,
      );
    }
    expect(callsTo(fetchImpl, "/api/co2", "GET")).toHaveLength(0);
  });

  it("reads a frame from older firmware as not running and asks the device nothing", async () => {
    const { fetchImpl } = renderCard(
      { solenoid_open: true, current_ph: 6.85, ph_electrode_health: 0.94 },
      { ...status, open: true, reason: null },
    );

    expect(
      await screen.findByText("co2 control is not running"),
    ).toBeTruthy();
    expect(screen.getByText("not running")).toBeTruthy();
    expect(screen.queryByText("dosing")).toBeNull();
    expect(screen.queryByText("05:30–15:15")).toBeNull();
    for (const name of ["hold open", "hold closed", "lock co2"]) {
      expect(screen.getByRole("button", { name })).toHaveProperty(
        "disabled",
        true,
      );
    }
    expect(fetchImpl).not.toHaveBeenCalled();
  });

  it("believes telemetry over a status it could not refresh", async () => {
    let offline = false;
    const { fetchImpl, frame } = renderCard(
      { ...metrics, solenoid_open: true, reason: null },
      { ...status, open: true, reason: null },
      (url, init) =>
        offline && url.endsWith("/api/co2") && (init?.method ?? "GET") === "GET"
          ? new Response("down", { status: 500 })
          : undefined,
    );

    expect(await screen.findByText("dosing")).toBeTruthy();
    await screen.findByText("05:30–15:15");

    offline = true;
    frame(latched);

    expect(await screen.findByText("pH below the floor")).toBeTruthy();
    await waitFor(() =>
      expect(callsTo(fetchImpl, "/api/co2", "GET")).toHaveLength(2),
    );
    expect(screen.getByText("closed")).toBeTruthy();
    expect(screen.queryByText("dosing")).toBeNull();
    expect(
      screen.getByText(
        "pH stayed below the floor; co2 stays off until you clear the latch",
      ),
    ).toBeTruthy();
    expect(screen.queryByText(/pH fell to/)).toBeNull();
    expect(screen.getByRole("button", { name: "clear" })).toHaveProperty(
      "disabled",
      false,
    );
    expect(
      screen.getByRole("button", { name: "hold open" }),
    ).toHaveProperty("disabled", true);
  });

  it("counts a renewed hold down from the full time again", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    renderCard(heldOpen, {
      ...status,
      open: true,
      reason: null,
      mode: "manual_on",
      override_expires_in_s: 3600,
    });

    await waitFor(() => expect(countdown()).toMatch(/in (1h 00m|59m 5\ds)$/));

    await act(() => vi.advanceTimersByTimeAsync(600_000));
    expect(countdown()).toMatch(/in (50m 0|49m 5)\ds$/);

    fireEvent.click(screen.getByRole("button", { name: "hold open" }));

    await waitFor(() => expect(countdown()).toMatch(/in (1h 00m|59m 5\ds)$/));
  });

  it("follows the clock when the timers were held back", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    renderCard(heldOpen, {
      ...status,
      open: true,
      reason: null,
      mode: "manual_on",
      override_expires_in_s: 3600,
    });

    await waitFor(() => expect(countdown()).toMatch(/in (1h 00m|59m 5\ds)$/));

    vi.setSystemTime(Date.now() + 1_800_000);
    await act(() => vi.advanceTimersByTimeAsync(1_000));

    expect(countdown()).toMatch(/in (30m 0|29m 5)\ds$/);
  });

  it("drops the refusal once telemetry reports a different state", async () => {
    const { frame } = renderCard(latched, latchedStatus, (url, init) =>
      url.endsWith("/api/co2/ph-latch") && init?.method === "DELETE"
        ? new Response("ph_low", { status: 409 })
        : undefined,
    );

    await screen.findByText(/pH fell to 6\.31/);
    fireEvent.click(screen.getByRole("button", { name: "clear" }));
    fireEvent.click(
      await screen.findByRole("button", { name: "clear the latch" }),
    );
    expect(
      await screen.findByText("refused: pH below the floor"),
    ).toBeTruthy();

    frame({ ...latched, current_ph: 6.4 });
    expect(screen.getByText("refused: pH below the floor")).toBeTruthy();

    frame({ ...latched, reason: "manual_lock", manual_lock: true });

    await waitFor(() =>
      expect(screen.queryByText("refused: pH below the floor")).toBeNull(),
    );
    expect(screen.queryByText("the device refused that")).toBeNull();
  });

  it("does not promise a lock survives a restart until the device has saved it", async () => {
    const { frame } = renderCard(metrics, status, (url) =>
      url.endsWith("/api/co2/lock")
        ? new Response("not stored", { status: 500 })
        : undefined,
    );

    fireEvent.click(await screen.findByRole("button", { name: "lock co2" }));
    expect(await screen.findByText(/could not store it/)).toBeTruthy();

    frame({
      ...metrics,
      reason: "manual_lock",
      manual_lock: true,
      lockout_unsaved: true,
    });

    expect(await screen.findByText(/may be lost on restart/)).toBeTruthy();
    expect(screen.queryByText(/also after a restart/)).toBeNull();

    frame({
      ...metrics,
      reason: "manual_lock",
      manual_lock: true,
      lockout_unsaved: false,
    });

    expect(await screen.findByText(/also after a restart/)).toBeTruthy();
    expect(screen.queryByText(/may be lost on restart/)).toBeNull();
  });

  it("warns about a pH latch held only in RAM with the manual lock off", async () => {
    const latched = { ...metrics, ph_latched: true, reason: "ph_low" as const };
    const { frame } = renderCard({ ...latched, lockout_unsaved: true }, status);
    expect(await screen.findByText(/may be lost on restart/)).toBeTruthy();

    frame({ ...latched, lockout_unsaved: false });
    expect(screen.queryByText(/may be lost on restart/)).toBeNull();
    expect(screen.getByRole("button", { name: "clear" })).toBeTruthy();
  });

  it("shows unknown persistence on firmware that omits the lockout flag", async () => {
    const legacy = { ...status };
    delete legacy.lockout_unsaved;
    renderCard({ ...metrics, manual_lock: true }, legacy);
    expect(
      await screen.findByText(/does not report whether it will survive/),
    ).toBeTruthy();
    expect(await screen.findByText("05:30–15:15")).toBeTruthy();
    expect(screen.queryByText(/also after a restart/)).toBeNull();
  });

  it("says the device could not be reached when a command gets no answer", async () => {
    renderCard(metrics, status, (url) => {
      if (url.endsWith("/api/co2/lock")) throw new TypeError("Failed to fetch");
      return undefined;
    });
    await screen.findByText("05:30–15:15");

    fireEvent.click(screen.getByRole("button", { name: "lock co2" }));

    expect(await screen.findByText("no connection to the device")).toBeTruthy();
    expect(
      screen.getByText(
        "the device did not answer, so it is not known whether the command arrived",
      ),
    ).toBeTruthy();
    expect(screen.queryByText("the device refused that")).toBeNull();
  });

  it("believes telemetry about the valve fault, not a status it read earlier", async () => {
    const { frame } = renderCard(metrics, { ...status, fault: "output_error" });
    await screen.findByText("05:30–15:15");

    expect(
      screen.queryByText("the valve output could not be driven"),
    ).toBeNull();
    expect(screen.queryByText("valve fault")).toBeNull();

    frame({ ...metrics, fault: "output_error" });

    expect(
      await screen.findByText("the valve output could not be driven"),
    ).toBeTruthy();
    expect(screen.getByText("valve fault")).toBeTruthy();

    frame({ ...metrics, fault: null });

    await waitFor(() =>
      expect(
        screen.queryByText("the valve output could not be driven"),
      ).toBeNull(),
    );
  });
});
