import { beforeEach, describe, expect, it, vi } from "vitest";
import { clocks } from "./clock";
import { baseUrl } from "./config";
import { createDebugClient } from "./debug-client";
import { sealingDevice } from "./testing";
import { ApiError } from "./transport";

const device = { host: "10.0.0.2", port: 80, token: "tok" };

beforeEach(() => clocks.forget(baseUrl(device)));

const state = {
  interlocks: { enabled: true, blocked: [] },
  outputs: [],
};

function jsonResponse(body: unknown, status = 200): Response {
  return new Response(JSON.stringify(body), {
    status,
    headers: { "content-type": "application/json" },
  });
}

function clientWith(response: Response) {
  const fetchImpl = vi.fn().mockResolvedValue(response);
  const client = createDebugClient({
    device,
    fetchImpl: sealingDevice(fetchImpl, device.token),
  });
  return { client, fetchImpl };
}

describe("createDebugClient", () => {
  it("reads the debug state", async () => {
    const { client, fetchImpl } = clientWith(jsonResponse(state));

    await expect(client.state()).resolves.toEqual(state);
    expect(fetchImpl.mock.calls[0]![0]).toBe("http://10.0.0.2:80/api/debug");
  });

  it.each([
    [{ group: "pumps", id: "uv" }, "/api/debug/pumps/uv"],
    [{ group: "reservoir", id: "ro_valve" }, "/api/debug/reservoir/ro_valve"],
    [{ group: "heaters", id: "sump" }, "/api/debug/heaters/sump"],
    [{ group: "sump_light", id: "light" }, "/api/debug/sump-light"],
    [{ group: "co2", id: "valve" }, "/api/debug/co2"],
  ] as const)("switches %o on its own path", async (target, path) => {
    const { client, fetchImpl } = clientWith(jsonResponse(state));

    await client.setSwitch(target, true);

    const [url, init] = fetchImpl.mock.calls[0]!;
    expect(url).toBe(`http://10.0.0.2:80${path}`);
    expect(init.method).toBe("PUT");
    expect(JSON.parse(init.body)).toEqual({ on: true, duration_s: null });
  });

  it("sets an RGBW duty without a duration", async () => {
    const { client, fetchImpl } = clientWith(jsonResponse(state));

    await client.setDuty("white", 35);

    const [url, init] = fetchImpl.mock.calls[0]!;
    expect(url).toBe("http://10.0.0.2:80/api/debug/rgbw/white");
    expect(JSON.parse(init.body)).toEqual({ duty_percent: 35, duration_s: null });
  });

  it("switches everything off with a POST", async () => {
    const { client, fetchImpl } = clientWith(jsonResponse(state));

    await client.allOff();

    const [url, init] = fetchImpl.mock.calls[0]!;
    expect(url).toBe("http://10.0.0.2:80/api/debug/all-off");
    expect(init.method).toBe("POST");
  });

  it("toggles the interlocks", async () => {
    const { client, fetchImpl } = clientWith(jsonResponse(state));

    await client.setInterlocks(false);

    const [url, init] = fetchImpl.mock.calls[0]!;
    expect(url).toBe("http://10.0.0.2:80/api/debug/interlocks");
    expect(JSON.parse(init.body)).toEqual({ enabled: false });
  });

  it("keeps the blocker name from a 409", async () => {
    const { client } = clientWith(new Response("sump_low", { status: 409 }));

    const failure = await client
      .setSwitch({ group: "pumps", id: "return" }, true)
      .catch((error: unknown) => error);

    expect(failure).toBeInstanceOf(ApiError);
    expect((failure as ApiError).status).toBe(409);
    expect((failure as ApiError).detail).toBe("sump_low");
  });
});
