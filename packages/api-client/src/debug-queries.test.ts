import {
  environmentManager,
  QueryClient,
  QueryObserver,
} from "@tanstack/react-query";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { clocks } from "./clock";
import { baseUrl } from "./config";
import { cacheDebugState, debugStateOptions } from "./debug-queries";
import type { DebugStateDto } from "./generated";
import { queryKeys } from "./query-keys";
import { sealingDevice } from "./testing";

const device = { host: "10.0.0.2", port: 80, token: "tok" };

const idle: DebugStateDto = {
  interlocks: { enabled: true, blocked: [] },
  outputs: [],
};

const switched: DebugStateDto = {
  interlocks: { enabled: true, blocked: [] },
  outputs: [
    {
      group: "pumps",
      id: "uv",
      on: true,
      duty_percent: null,
      remaining_s: 600,
      fault: null,
    },
  ],
};

const respond = (body: unknown) =>
  vi
    .fn()
    .mockImplementation(async () => new Response(JSON.stringify(body)));

const observe = (
  client: QueryClient,
  fetchImpl: ReturnType<typeof respond>,
  enabled: boolean,
) =>
  new QueryObserver(
    client,
    debugStateOptions(
      { device, fetchImpl: sealingDevice(fetchImpl, device.token) },
      enabled,
    ),
  ).subscribe(() => undefined);

describe("useDebugState options", () => {
  beforeEach(() => {
    vi.useFakeTimers();
    environmentManager.setIsServer(() => false);
    clocks.forget(baseUrl(device));
  });

  afterEach(() => {
    environmentManager.setIsServer(() => typeof window === "undefined");
    vi.useRealTimers();
  });

  it("makes no request while disabled", async () => {
    const client = new QueryClient();
    const fetchImpl = respond(idle);

    const stop = observe(client, fetchImpl, false);
    await vi.advanceTimersByTimeAsync(5_000);
    stop();

    expect(fetchImpl).not.toHaveBeenCalled();
  });

  it("fetches when enabled and polls again after a second", async () => {
    const client = new QueryClient();
    const fetchImpl = respond(idle);

    const stop = observe(client, fetchImpl, true);
    await vi.advanceTimersByTimeAsync(0);

    expect(fetchImpl).toHaveBeenCalledTimes(1);
    expect(fetchImpl.mock.calls[0]![0]).toBe("http://10.0.0.2:80/api/debug");
    expect(client.getQueryData(queryKeys.debug(device))).toEqual(idle);

    await vi.advanceTimersByTimeAsync(1_000);

    expect(fetchImpl).toHaveBeenCalledTimes(2);
    stop();
  });
});

describe("cacheDebugState", () => {
  it("stores the state a command returned", async () => {
    const client = new QueryClient();

    await cacheDebugState(client, device, switched);

    expect(client.getQueryData(queryKeys.debug(device))).toEqual(switched);
  });

  it("does not let a poll that started earlier overwrite it", async () => {
    const client = new QueryClient({
      defaultOptions: { queries: { retry: false } },
    });
    let answer: (state: DebugStateDto) => void = () => undefined;

    const read = client
      .fetchQuery({
        queryKey: queryKeys.debug(device),
        queryFn: () =>
          new Promise<DebugStateDto>((resolve) => {
            answer = resolve;
          }),
      })
      .catch(() => undefined);

    await cacheDebugState(client, device, switched);
    answer(idle);
    await read;

    expect(client.getQueryData(queryKeys.debug(device))).toEqual(switched);
  });
});
