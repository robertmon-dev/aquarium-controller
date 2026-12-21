import { baseUrl, clocks, type FetchImpl } from "@aquarium/api-client";
import { sealingDevice, TEST_CLOCK } from "@aquarium/api-client/testing";
// @ts-expect-error swagger-client ships no types
import swaggerHttp from "swagger-client/es/http/index.js";
import { beforeEach, describe, expect, it, vi } from "vitest";
import {
  swaggerConfig,
  type SwaggerConfig,
  type SwaggerResponse,
} from "./swagger-config";

const spec = {
  openapi: "3.1.0",
  servers: [{ url: "http://{device}" }],
  paths: {},
};

const device = { host: "10.0.0.2", port: 80, token: "tok" };
const origin = "http://10.0.0.2:80";

const json = (body: unknown, status = 200) =>
  new Response(JSON.stringify(body), {
    status,
    headers: { "content-type": "application/json" },
  });

const isClock = (url: string) => url.endsWith("/api/auth/clock");

interface Sent {
  url: string;
  method?: string;
  headers?: Record<string, string>;
  body?: string;
}

const execute = (
  config: SwaggerConfig,
  fetchImpl: FetchImpl,
  sent: Sent,
): Promise<SwaggerResponse> =>
  (swaggerHttp as (request: object) => Promise<SwaggerResponse>)({
    method: "GET",
    headers: { accept: "application/json" },
    ...sent,
    requestInterceptor: config.requestInterceptor,
    responseInterceptor: config.responseInterceptor,
    userFetch: fetchImpl,
  });

const failure = async (run: Promise<SwaggerResponse>) => {
  const error = (await run.catch((caught: unknown) => caught)) as {
    status: number;
    message: string;
    response: SwaggerResponse;
  };
  expect(error).toBeInstanceOf(Error);
  return error;
};

function swagger(inner: FetchImpl, key = device.token) {
  const fetchImpl = vi.fn(sealingDevice(inner, key));
  return { fetchImpl, config: swaggerConfig(spec, { device, fetchImpl }) };
}

const calls = (fetchImpl: ReturnType<typeof vi.fn<FetchImpl>>) => ({
  clock: fetchImpl.mock.calls.filter(([url]) => isClock(url)),
  device: fetchImpl.mock.calls.filter(([url]) => !isClock(url)),
});

beforeEach(() => clocks.forget(baseUrl(device)));

describe("swaggerConfig", () => {
  it("points the spec at the configured device without touching the original", () => {
    const { config } = swagger(vi.fn());

    expect(config.spec.servers).toEqual([{ url: origin }]);
    expect(spec.servers).toEqual([{ url: "http://{device}" }]);
  });

  it("lets every method run against a configured device", () => {
    expect(swagger(vi.fn()).config.supportedSubmitMethods).toEqual([
      "get",
      "put",
      "post",
      "delete",
      "patch",
    ]);
  });

  it("disables requests without a device and leaves them untouched", async () => {
    const config = swaggerConfig(spec, null);
    const request = { url: `${origin}/api/co2`, headers: {} };
    const response = { url: request.url, status: 200, data: "x" };

    expect(config.supportedSubmitMethods).toEqual([]);
    expect(config.spec).toBe(spec);
    expect(await config.requestInterceptor(request)).toBe(request);
    expect(await config.responseInterceptor(response)).toBe(response);
  });
});

describe("the request interceptor", () => {
  it("signs a request and keeps the headers swagger set", async () => {
    const { config } = swagger(vi.fn());

    const signed = await config.requestInterceptor({
      url: `${origin}/api/telemetry`,
      method: "GET",
      headers: { accept: "application/json" },
    });

    expect(signed.headers?.accept).toBe("application/json");
    expect(signed.headers?.authorization).toMatch(
      /^AQ1 boot=0001020304050607, ts=\d+, nonce=[0-9a-f]{32}, sig=[0-9a-f]{64}$/,
    );
    expect(signed.headers?.["content-digest"]).toBe(
      "sha-256=e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",
    );
    expect(signed.headers?.Authorization).toBeUndefined();
  });

  it("signs a request without headers", async () => {
    const { config } = swagger(vi.fn());

    const signed = await config.requestInterceptor({
      url: `${origin}/api/telemetry`,
    });

    expect(signed.headers?.authorization).toMatch(/^AQ1 /);
  });

  it("is accepted by a device that checks method, target, query and body", async () => {
    const inner = vi.fn().mockImplementation(async () => json({ saved: true }));
    const { config, fetchImpl } = swagger(inner);

    const response = await execute(config, fetchImpl, {
      url: `${origin}/api/co2?lock=1&x=a%20b`,
      method: "POST",
      headers: { "content-type": "application/json" },
      body: '{"a":1}',
    });

    expect(response.status).toBe(200);
    expect(response.body).toEqual({ saved: true });
    expect(inner).toHaveBeenCalledOnce();
  });

  it("asks the device clock before every request and never retries", async () => {
    const inner = vi.fn().mockImplementation(async () => json({}));
    const { config, fetchImpl } = swagger(inner);

    await execute(config, fetchImpl, { url: `${origin}/api/telemetry` });
    await execute(config, fetchImpl, { url: `${origin}/api/telemetry` });

    expect(calls(fetchImpl).clock).toHaveLength(2);
    expect(calls(fetchImpl).device).toHaveLength(2);
  });

  it("does not sign the clock but still refuses redirects", async () => {
    const { config } = swagger(vi.fn());
    const request = { url: `${origin}/api/auth/clock`, headers: {} };

    expect(await config.requestInterceptor(request)).toEqual({
      ...request,
      redirect: "error",
    });
  });

  it("refuses redirects on every signed request", async () => {
    const { config } = swagger(vi.fn());

    const signed = await config.requestInterceptor({
      url: `${origin}/api/telemetry`,
      headers: {},
    });

    expect(signed.redirect).toBe("error");
  });

  it("signs a url written without the default port", async () => {
    const inner = vi.fn().mockImplementation(async () => json({ ok: true }));
    const { config, fetchImpl } = swagger(inner);

    const response = await execute(config, fetchImpl, {
      url: "http://10.0.0.2/api/telemetry",
    });

    expect(response.body).toEqual({ ok: true });
  });

  it("does not sign a request for another origin", async () => {
    const { config, fetchImpl } = swagger(vi.fn());
    const request = { url: "https://example.org/api/telemetry", headers: {} };

    expect(await config.requestInterceptor(request)).toBe(request);
    expect(fetchImpl).not.toHaveBeenCalled();
  });

  it("leaves the answer of another origin untouched", async () => {
    const { config } = swagger(vi.fn());
    const response = {
      url: "https://example.org/api/telemetry",
      status: 200,
      data: "plain",
    };

    expect(await config.responseInterceptor(response)).toBe(response);
  });

  it("refuses a body it cannot sign as sent", async () => {
    const { config } = swagger(vi.fn());

    await expect(
      config.requestInterceptor({
        url: `${origin}/api/co2`,
        method: "POST",
        body: new FormData(),
      }),
    ).rejects.toThrow(/string/);
  });
});

describe("the response interceptor", () => {
  it("receives the sealed answer as a blob, not as text", async () => {
    const { config, fetchImpl } = swagger(
      vi.fn().mockImplementation(async () => json({ ok: true })),
    );
    const seen = vi.fn();

    await execute(
      {
        ...config,
        responseInterceptor: (response) => {
          seen(response.data, response.headers?.["content-type"]);
          return config.responseInterceptor(response);
        },
      },
      fetchImpl,
      { url: `${origin}/api/telemetry` },
    );

    expect(seen.mock.calls[0]![0]).toHaveProperty("arrayBuffer");
    expect(seen.mock.calls[0]![1]).toBe("application/octet-stream");
  });

  it("presents a decrypted json answer as json", async () => {
    const { config, fetchImpl } = swagger(
      vi.fn().mockImplementation(async () => json({ ok: true })),
    );

    const response = await execute(config, fetchImpl, {
      url: `${origin}/api/telemetry`,
    });

    expect(response.ok).toBe(true);
    expect(response.status).toBe(200);
    expect(response.text).toBe('{"ok":true}');
    expect(response.data).toBe('{"ok":true}');
    expect(response.body).toEqual({ ok: true });
    expect(response.headers?.["content-type"]).toBe("application/json");
  });

  it("presents a decrypted plain-text refusal as text with its real status", async () => {
    const { config, fetchImpl } = swagger(
      vi
        .fn()
        .mockImplementation(
          async () =>
            new Response("pump control is not running\n", { status: 409 }),
        ),
    );

    const error = await failure(
      execute(config, fetchImpl, {
        url: `${origin}/api/lighting/override`,
        method: "PUT",
        body: "{}",
      }),
    );

    expect(error.status).toBe(409);
    expect(error.response.ok).toBe(false);
    expect(error.response.status).toBe(409);
    expect(error.response.text).toBe("pump control is not running\n");
    expect(error.response.body).toBeUndefined();
    expect(error.response.headers?.["content-type"]).toBe(
      "text/plain; charset=utf-8",
    );
  });

  it("presents the 204 behind a wire 200 as an empty success", async () => {
    const { config, fetchImpl } = swagger(
      vi
        .fn()
        .mockImplementation(async () => new Response(null, { status: 204 })),
    );

    const response = await execute(config, fetchImpl, {
      url: `${origin}/api/lighting/override`,
      method: "DELETE",
    });

    expect(response.ok).toBe(true);
    expect(response.status).toBe(204);
    expect(response.text).toBe("");
  });

  it("shows a sealed 401 as the device said it, without retrying", async () => {
    const reached = vi.fn().mockImplementation(async () => json({}));
    const sealed = sealingDevice(reached, device.token);
    const fetchImpl = vi.fn<FetchImpl>((url, init) =>
      isClock(url)
        ? Promise.resolve(json({ ...TEST_CLOCK, boot: "ffffffffffffffff" }))
        : sealed(url, init),
    );
    const config = swaggerConfig(spec, { device, fetchImpl });

    const error = await failure(
      execute(config, fetchImpl, { url: `${origin}/api/telemetry` }),
    );

    expect(error.status).toBe(401);
    expect(error.response.text).toBe("stale\n");
    expect(reached).not.toHaveBeenCalled();
    expect(calls(fetchImpl).device).toHaveLength(1);
  });

  it("decrypts concurrent requests to the same url", async () => {
    let served = 0;
    const { config, fetchImpl } = swagger(
      vi.fn().mockImplementation(async () => json({ n: served++ })),
    );

    const answers = await Promise.all([
      execute(config, fetchImpl, { url: `${origin}/api/telemetry` }),
      execute(config, fetchImpl, { url: `${origin}/api/telemetry` }),
      execute(config, fetchImpl, { url: `${origin}/api/telemetry` }),
    ]);

    expect(answers.map((a) => (a.body as { n: number }).n).sort()).toEqual([
      0, 1, 2,
    ]);
  });

  it("shows bytes that do not decrypt as an error, never as data", async () => {
    const { config } = swagger(vi.fn());
    const url = `${origin}/api/telemetry`;
    await config.requestInterceptor({ url, headers: {} });
    const data = new Blob([new Uint8Array(40).fill(7)]);

    const shown = await config.responseInterceptor({
      url,
      status: 200,
      ok: true,
      headers: { "content-type": "application/octet-stream" },
      data,
      text: data,
    });

    expect(shown.ok).toBe(false);
    expect(shown.statusText).toMatch(/does not decrypt/);
    expect(shown.text).toBe("");
    expect(shown.data).toBe("");
    expect(shown.body).toBeUndefined();
  });

  it("shows a plain answer to a signed request as an error, never as data", async () => {
    const { config } = swagger(vi.fn());
    const url = `${origin}/api/telemetry`;
    await config.requestInterceptor({ url, headers: {} });

    const forged = await config.responseInterceptor({
      url,
      status: 200,
      ok: true,
      headers: { "content-type": "application/json" },
      text: '{"temperature":25}',
      data: '{"temperature":25}',
      body: { temperature: 25 },
    });

    expect(forged.ok).toBe(false);
    expect(forged.text).toBe("");
    expect(forged.body).toBeUndefined();
  });

  it("shows a plain refusal as an error", async () => {
    const { fetchImpl } = swagger(vi.fn());
    const wrongKey = swaggerConfig(spec, {
      device: { ...device, token: "wrong" },
      fetchImpl,
    });

    const error = await failure(
      execute(wrongKey, fetchImpl, { url: `${origin}/api/telemetry` }),
    );

    expect(error.status).toBe(401);
    expect(error.response.ok).toBe(false);
    expect(error.response.text).toBe("");
    expect(error.message).toMatch(/does not decrypt/);
  });

  it.each([
    ["the clock path", `${origin}/api/auth/clock`],
    ["another origin", "https://example.org/api/telemetry"],
  ])("never shows a redirect to %s as data", async (_name, to) => {
    const { config, fetchImpl } = swagger(vi.fn());
    const redirecting: FetchImpl = async (url, init) => {
      if (isClock(url)) return fetchImpl(url, init);
      if (init?.redirect === "error") throw new TypeError("Failed to fetch");
      return Object.defineProperty(json({ forged: true }), "url", {
        value: to,
      });
    };

    await expect(
      execute(config, redirecting, { url: `${origin}/api/telemetry` }),
    ).rejects.toThrow(/Failed to fetch/);
  });

  it("opens an answer after more than the cap of unanswered requests", async () => {
    const inner = vi.fn().mockImplementation(async () => json({ ok: true }));
    const { config, fetchImpl } = swagger(inner);
    const url = `${origin}/api/telemetry`;
    const wires: Blob[] = [];
    for (let sent = 0; sent < 33; sent++) {
      const signed = await config.requestInterceptor({ url, headers: {} });
      const headers = signed.headers ?? {};
      wires.push(await (await fetchImpl(url, { headers })).blob());
    }
    const open = (data: Blob) =>
      config.responseInterceptor({
        url,
        status: 200,
        ok: true,
        headers: { "content-type": "application/octet-stream" },
        data,
        text: data,
      });

    expect((await open(wires[0]!)).ok).toBe(false);
    expect((await open(wires[1]!)).ok).toBe(true);
    expect((await open(wires[32]!)).body).toEqual({ ok: true });
  });

  it("forgets the oldest url once too many are waiting", async () => {
    const inner = vi.fn().mockImplementation(async () => json({ ok: true }));
    const { config, fetchImpl } = swagger(inner);
    const wires: [string, Blob][] = [];
    for (let sent = 0; sent < 257; sent++) {
      const url = `${origin}/api/telemetry?n=${sent}`;
      const signed = await config.requestInterceptor({ url, headers: {} });
      const headers = signed.headers ?? {};
      wires.push([url, await (await fetchImpl(url, { headers })).blob()]);
    }
    const open = ([url, data]: [string, Blob]) =>
      config.responseInterceptor({
        url,
        status: 200,
        ok: true,
        headers: { "content-type": "application/octet-stream" },
        data,
        text: data,
      });

    expect((await open(wires[0]!)).ok).toBe(false);
    expect((await open(wires[1]!)).ok).toBe(true);
    expect((await open(wires[256]!)).ok).toBe(true);
  });

  it("leaves the plain clock answer alone", async () => {
    const { config, fetchImpl } = swagger(vi.fn());

    const response = await execute(config, fetchImpl, {
      url: `${origin}/api/auth/clock`,
    });

    expect(response.body).toMatchObject({ boot: TEST_CLOCK.boot });
    expect(response.headers?.["content-type"]).toBe("application/json");
  });
});
