import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { clocks } from "./clock";
import { baseUrl } from "./config";
import {
  openResponse,
  parseAuthorization,
  responseKey,
  signRequest,
} from "./signing";
import { sealingDevice, TEST_CLOCK } from "./testing";
import {
  ApiError,
  deviceResponseKey,
  request,
  signedFetch,
  signedHeaders,
  type FetchImpl,
} from "./transport";

const device = { host: "10.0.0.2", port: 80, token: "tok" };

const json = (body: unknown, status = 200) =>
  new Response(JSON.stringify(body), {
    status,
    headers: { "content-type": "application/json" },
  });

const transportFor = (inner: FetchImpl, key = device.token) => ({
  device,
  fetchImpl: sealingDevice(inner, key),
});

const clockOr =
  (answer: () => Response): FetchImpl =>
  async (url) =>
    url.endsWith("/api/auth/clock") ? json(TEST_CLOCK) : answer();

const sentHeaders = (inner: ReturnType<typeof vi.fn<FetchImpl>>, call = 0) =>
  new Headers(inner.mock.calls[call]![1]?.headers);

beforeEach(() => clocks.forget(baseUrl(device)));
afterEach(() => vi.restoreAllMocks());

describe("request", () => {
  it("signs the request and decrypts the answer", async () => {
    const inner = vi.fn<FetchImpl>().mockResolvedValue(json({ ok: true }));
    await expect(
      request(transportFor(inner), "/api/telemetry"),
    ).resolves.toEqual({
      ok: true,
    });
    const [url] = inner.mock.calls[0]!;
    expect(url).toBe("http://10.0.0.2:80/api/telemetry");
    const headers = sentHeaders(inner);
    expect(headers.get("authorization")).toMatch(
      /^AQ1 boot=0001020304050607, ts=\d+, nonce=[0-9a-f]{32}, sig=[0-9a-f]{64}$/,
    );
    expect(headers.get("content-digest")).toBe(
      "sha-256=e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",
    );
    expect(headers.has("content-type")).toBe(false);
  });

  it("asks the device clock once and reuses it", async () => {
    const outer = vi.fn(
      sealingDevice(
        vi.fn<FetchImpl>().mockImplementation(async () => json({})),
        device.token,
      ),
    );
    const transport = { device, fetchImpl: outer };
    await request(transport, "/api/telemetry");
    await request(transport, "/api/telemetry");
    const clockCalls = outer.mock.calls.filter(([url]) =>
      url.endsWith("/api/auth/clock"),
    );
    expect(clockCalls).toHaveLength(1);
  });

  it("refreshes the clock and retries once on a sealed stale", async () => {
    const inner = vi
      .fn<FetchImpl>()
      .mockResolvedValueOnce(new Response("stale\n", { status: 401 }))
      .mockResolvedValueOnce(json({ ok: true }));
    await expect(
      request(transportFor(inner), "/api/telemetry"),
    ).resolves.toEqual({ ok: true });
    expect(inner).toHaveBeenCalledTimes(2);
    const nonces = [0, 1].map(
      (call) =>
        parseAuthorization(sentHeaders(inner, call).get("authorization"))!
          .nonce,
    );
    expect(nonces[0]).not.toEqual(nonces[1]);
  });

  it("recovers when the device has rebooted since the clock was learned", async () => {
    clocks.learn(baseUrl(device), { boot: "ffffffffffffffff", now: 100 });
    const outer = vi.fn(
      sealingDevice(
        vi.fn<FetchImpl>().mockResolvedValue(json({ ok: true })),
        device.token,
      ),
    );
    await expect(
      request({ device, fetchImpl: outer }, "/api/telemetry"),
    ).resolves.toEqual({ ok: true });
    const clockCalls = outer.mock.calls.filter(([url]) =>
      url.endsWith("/api/auth/clock"),
    );
    expect(clockCalls).toHaveLength(1);
  });

  it("gives up after a second sealed stale", async () => {
    const inner = vi
      .fn<FetchImpl>()
      .mockImplementation(async () => new Response("stale\n", { status: 401 }));
    await expect(
      request(transportFor(inner), "/api/telemetry"),
    ).rejects.toMatchObject({ kind: "unauthorized" });
    expect(inner).toHaveBeenCalledTimes(2);
  });

  it("reports a sealed replayed as unauthorized without retrying", async () => {
    const inner = vi
      .fn<FetchImpl>()
      .mockResolvedValue(new Response("replayed\n", { status: 401 }));
    await expect(
      request(transportFor(inner), "/api/telemetry"),
    ).rejects.toMatchObject({ kind: "unauthorized", detail: "replayed" });
    expect(inner).toHaveBeenCalledTimes(1);
  });

  it("never retries a plain 401, even one that says stale", async () => {
    const forged = vi.fn<FetchImpl>(
      clockOr(() => new Response("stale\n", { status: 401 })),
    );
    await expect(
      request({ device, fetchImpl: forged }, "/api/telemetry"),
    ).rejects.toMatchObject({
      kind: "unauthorized",
      message: "device rejected the api token",
    });
    const signedCalls = forged.mock.calls.filter(
      ([url]) => !url.endsWith("/api/auth/clock"),
    );
    expect(signedCalls).toHaveLength(1);
  });

  it("says the outcome of a write is unknown after a plain 401", async () => {
    const forged = vi.fn<FetchImpl>(
      clockOr(() => new Response("stale\n", { status: 401 })),
    );
    const error = await request(
      { device, fetchImpl: forged },
      "/api/co2/lock",
      { method: "PUT", body: "{}" },
    ).catch((caught: unknown) => caught);
    expect(error).toMatchObject({ kind: "unauthorized" });
    expect((error as ApiError).message).toMatch(/may have been applied/);
    const signedCalls = forged.mock.calls.filter(
      ([url]) => !url.endsWith("/api/auth/clock"),
    );
    expect(signedCalls).toHaveLength(1);
  });

  it("reports a sealed 401 that reaches the body as unauthorized", async () => {
    const honest = sealingDevice(
      vi
        .fn<FetchImpl>()
        .mockResolvedValue(new Response("stale\n", { status: 401 })),
      device.token,
    );
    const rewritten: FetchImpl = async (url, init) => {
      const response = await honest(url, init);
      return url.endsWith("/api/auth/clock")
        ? response
        : new Response(await response.arrayBuffer(), { status: 200 });
    };
    await expect(
      request({ device, fetchImpl: rewritten }, "/api/telemetry"),
    ).rejects.toMatchObject({ kind: "unauthorized" });
  });

  it("is refused by a device holding another key", async () => {
    const inner = vi.fn<FetchImpl>().mockResolvedValue(json({}));
    await expect(
      request(transportFor(inner, "other"), "/api/telemetry"),
    ).rejects.toMatchObject({ kind: "unauthorized" });
    expect(inner).not.toHaveBeenCalled();
  });

  it("reports a sealed 403 as forbidden", async () => {
    const inner = vi
      .fn<FetchImpl>()
      .mockResolvedValue(
        new Response("this token may only read\n", { status: 403 }),
      );
    await expect(
      request(transportFor(inner), "/api/co2/lock", {
        method: "PUT",
        body: "{}",
      }),
    ).rejects.toMatchObject({ kind: "forbidden", status: 403 });
  });

  it("carries the decrypted reason of a failed request", async () => {
    const inner = vi
      .fn<FetchImpl>()
      .mockResolvedValue(new Response("drain is running\n", { status: 409 }));
    await expect(
      request(transportFor(inner), "/api/water-change", {
        method: "POST",
        body: "{}",
      }),
    ).rejects.toMatchObject({
      kind: "status",
      status: 409,
      detail: "drain is running",
    });
  });

  it("treats a decrypted 204 as no body", async () => {
    const inner = vi
      .fn<FetchImpl>()
      .mockResolvedValue(new Response(null, { status: 204 }));
    await expect(
      request(transportFor(inner), "/api/lighting/override", {
        method: "DELETE",
      }),
    ).resolves.toBeUndefined();
  });

  it("treats a decrypted 202 as no body", async () => {
    const inner = vi
      .fn<FetchImpl>()
      .mockResolvedValue(new Response(null, { status: 202 }));
    await expect(
      request(transportFor(inner), "/api/water-change", {
        method: "POST",
        body: "{}",
      }),
    ).resolves.toBeUndefined();
  });

  it("reports a decrypted body that is not json as malformed", async () => {
    const inner = vi
      .fn<FetchImpl>()
      .mockResolvedValue(new Response("<html>nope", { status: 200 }));
    await expect(
      request(transportFor(inner), "/api/telemetry"),
    ).rejects.toMatchObject({
      kind: "malformed",
      status: 200,
    });
  });

  it("reports a body that does not decrypt as malformed without the wire status", async () => {
    const fetchImpl = vi.fn<FetchImpl>(
      clockOr(() => new Response("plain", { status: 200 })),
    );
    const error = await request({ device, fetchImpl }, "/api/telemetry").catch(
      (caught: unknown) => caught,
    );
    expect(error).toMatchObject({ kind: "malformed" });
    expect((error as ApiError).status).toBeUndefined();
  });

  it("reports a sealed body above the limit as malformed", async () => {
    const inner = vi
      .fn<FetchImpl>()
      .mockResolvedValue(
        new Response(`"${"x".repeat(17_000)}"`, { status: 200 }),
      );
    await expect(
      request(transportFor(inner), "/api/telemetry"),
    ).rejects.toMatchObject({
      kind: "malformed",
    });
  });

  it("reports a 401 body above the limit as malformed", async () => {
    const inner = vi
      .fn<FetchImpl>()
      .mockResolvedValue(new Response("s".repeat(17_000), { status: 401 }));
    await expect(
      request(transportFor(inner), "/api/telemetry"),
    ).rejects.toMatchObject({
      kind: "malformed",
    });
  });

  it("reports a body that breaks off mid-stream as a transport error", async () => {
    const broken = () =>
      new Response(
        new ReadableStream<Uint8Array>({
          start(controller) {
            controller.enqueue(new Uint8Array([1, 2, 3]));
            controller.error(new TypeError("connection reset"));
          },
        }),
        { status: 200 },
      );
    const fetchImpl = vi.fn<FetchImpl>(clockOr(broken));
    await expect(
      request({ device, fetchImpl }, "/api/telemetry"),
    ).rejects.toMatchObject({
      kind: "transport",
    });
  });

  it("reports a clock answer it cannot use as malformed without the wire status", async () => {
    const fetchImpl = vi
      .fn<FetchImpl>()
      .mockResolvedValue(json({ boot: "nope", now: -1 }));
    const error = await request({ device, fetchImpl }, "/api/telemetry").catch(
      (caught: unknown) => caught,
    );
    expect(error).toMatchObject({ kind: "malformed" });
    expect((error as ApiError).status).toBeUndefined();
  });

  it("reports a clock beyond the signable range as malformed", async () => {
    const fetchImpl = vi
      .fn<FetchImpl>()
      .mockResolvedValue(json({ boot: TEST_CLOCK.boot, now: 5_000_000_000 }));
    await expect(
      request({ device, fetchImpl }, "/api/telemetry"),
    ).rejects.toMatchObject({
      kind: "malformed",
    });
  });

  it("reports a clock that runs past the signable range as malformed", async () => {
    const fetchImpl = vi.fn<FetchImpl>(async (url) =>
      url.endsWith("/api/auth/clock")
        ? json({ boot: TEST_CLOCK.boot, now: 0xffffffff })
        : new Response("plain", { status: 200 }),
    );
    await request({ device, fetchImpl }, "/api/telemetry").catch(
      () => undefined,
    );
    const later = Date.now() + 10_000;
    vi.spyOn(Date, "now").mockReturnValue(later);
    fetchImpl.mockClear();
    await expect(
      request({ device, fetchImpl }, "/api/telemetry"),
    ).rejects.toMatchObject({
      kind: "malformed",
    });
    expect(fetchImpl).not.toHaveBeenCalled();
  });

  it("reports an unreachable device as a transport error", async () => {
    const fetchImpl = vi
      .fn<FetchImpl>()
      .mockRejectedValue(new TypeError("offline"));
    await expect(
      request({ device, fetchImpl }, "/api/telemetry"),
    ).rejects.toBeInstanceOf(ApiError);
    await expect(
      request({ device, fetchImpl }, "/api/telemetry"),
    ).rejects.toMatchObject({
      kind: "transport",
    });
  });
});

describe("signedFetch", () => {
  it("signs the target as the url sends it", async () => {
    const inner = vi.fn<FetchImpl>().mockResolvedValue(json({}));
    await signedFetch(transportFor(inner), "/api/telemetry?note=a b");
    const authorization = sentHeaders(inner).get("authorization");
    const auth = parseAuthorization(authorization)!;
    const expected = signRequest(device.token, {
      method: "GET",
      target: "/api/telemetry?note=a%20b",
      boot: TEST_CLOCK.boot,
      ts: auth.ts,
      nonce: auth.nonce,
      body: new Uint8Array(),
    });
    expect(authorization).toBe(expected.authorization);
  });

  it("sends and signs the method in upper case", async () => {
    const inner = vi
      .fn<FetchImpl>()
      .mockResolvedValue(new Response(null, { status: 204 }));
    await signedFetch(transportFor(inner), "/api/lighting/override", {
      method: "delete",
    });
    expect(inner.mock.calls[0]![1]?.method).toBe("DELETE");
  });

  it("refuses a body it cannot sign as sent", async () => {
    const inner = vi.fn<FetchImpl>().mockResolvedValue(json({}));
    await expect(
      signedFetch(transportFor(inner), "/api/co2/lock", {
        method: "PUT",
        body: new Blob(["{}"]),
      }),
    ).rejects.toBeInstanceOf(TypeError);
    expect(inner).not.toHaveBeenCalled();
  });

  it("is refused when the body changes after signing", async () => {
    const inner = vi.fn<FetchImpl>().mockResolvedValue(json({}));
    const honest = sealingDevice(inner, device.token);
    const tamper: FetchImpl = (url, init) =>
      honest(
        url,
        init?.body === undefined ? init : { ...init, body: '{"on":true}' },
      );
    await expect(
      request({ device, fetchImpl: tamper }, "/api/co2/lock", {
        method: "PUT",
        body: '{"on":false}',
      }),
    ).rejects.toMatchObject({ kind: "unauthorized" });
    expect(inner).not.toHaveBeenCalled();
  });

  it("is refused when the digest does not match the body", async () => {
    const inner = vi.fn<FetchImpl>().mockResolvedValue(json({}));
    const honest = sealingDevice(inner, device.token);
    const tamper: FetchImpl = (url, init) => {
      const headers = new Headers(init?.headers);
      if (headers.has("content-digest"))
        headers.set("content-digest", `sha-256=${"0".repeat(64)}`);
      return honest(url, { ...init, headers });
    };
    await expect(
      request({ device, fetchImpl: tamper }, "/api/co2/lock", {
        method: "PUT",
        body: "{}",
      }),
    ).rejects.toMatchObject({ kind: "unauthorized" });
    expect(inner).not.toHaveBeenCalled();
  });

  it("keeps the headers of a Headers instance", async () => {
    const inner = vi.fn<FetchImpl>().mockResolvedValue(json({}));
    await signedFetch(transportFor(inner), "/api/telemetry", {
      headers: new Headers({ accept: "application/json", "x-trace": "7" }),
    });
    const headers = sentHeaders(inner);
    expect(headers.get("x-trace")).toBe("7");
    expect(headers.get("accept")).toBe("application/json");
    expect(headers.get("authorization")).toMatch(/^AQ1 /);
  });

  it("does not let the caller override the signature headers", async () => {
    const inner = vi.fn<FetchImpl>().mockResolvedValue(json({ ok: true }));
    await expect(
      request(transportFor(inner), "/api/co2/lock", {
        method: "PUT",
        body: "{}",
        headers: {
          Authorization: "Bearer tok",
          "Content-Digest": `sha-256=${"0".repeat(64)}`,
          "Content-Type": "text/plain",
        },
      }),
    ).resolves.toEqual({ ok: true });
    const headers = sentHeaders(inner);
    expect(headers.get("authorization")).toMatch(/^AQ1 /);
    expect(headers.get("content-type")).toBe("text/plain");
  });

  it("marks a body as json unless the caller says otherwise", async () => {
    const inner = vi.fn<FetchImpl>().mockResolvedValue(json({}));
    await signedFetch(transportFor(inner), "/api/co2/lock", {
      method: "PUT",
      body: "{}",
    });
    expect(sentHeaders(inner).get("content-type")).toBe("application/json");
  });
});

describe("sealingDevice", () => {
  const url = "http://10.0.0.2:80/api/telemetry";
  const signed = (
    boot: string,
    ts: number,
    requestNonce = nonce,
  ) => ({
    headers: {
      authorization: signRequest(device.token, {
        method: "GET",
        target: "/api/telemetry",
        boot,
        ts,
        nonce: requestNonce,
        body: new Uint8Array(),
      }).authorization,
      "content-digest":
        "sha-256=e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",
    },
  });
  const nonce = new Uint8Array(16).fill(1);
  const sealedReason = async (response: Response) => {
    const opened = openResponse(
      responseKey(device.token),
      nonce,
      new Uint8Array(await response.arrayBuffer()),
    );
    return [
      response.status,
      opened?.status,
      new TextDecoder().decode(opened?.body).trim(),
    ];
  };

  it("answers a sealed stale for another boot or a time outside the window", async () => {
    const double = sealingDevice(
      vi.fn<FetchImpl>().mockResolvedValue(json({})),
      device.token,
    );
    expect(
      await sealedReason(
        await double(url, signed("ffffffffffffffff", TEST_CLOCK.now)),
      ),
    ).toEqual([401, 401, "stale"]);
    expect(
      await sealedReason(
        await double(url, signed(TEST_CLOCK.boot, TEST_CLOCK.now + 31)),
      ),
    ).toEqual([401, 401, "stale"]);
  });

  it("answers a sealed replayed for a reused nonce", async () => {
    const double = sealingDevice(
      vi.fn<FetchImpl>().mockResolvedValue(json({})),
      device.token,
    );
    const init = signed(TEST_CLOCK.boot, TEST_CLOCK.now);
    expect((await double(url, init)).status).toBe(200);
    expect(await sealedReason(await double(url, init))).toEqual([
      401,
      401,
      "replayed",
    ]);
  });

  it("answers a plain unauthorized for a bad signature", async () => {
    const double = sealingDevice(
      vi.fn<FetchImpl>().mockResolvedValue(json({})),
      "other",
    );
    const response = await double(url, signed(TEST_CLOCK.boot, TEST_CLOCK.now));
    expect([response.status, await response.text()]).toEqual([
      401,
      "unauthorized\n",
    ]);
  });
});

describe("deviceResponseKey", () => {
  it("derives the response key once per token", () => {
    const key = deviceResponseKey("memo-token");
    expect(key).toEqual(responseKey("memo-token"));
    expect(deviceResponseKey("memo-token")).toBe(key);
  });
});

describe("the message of a refusal", () => {
  const refusal = async (body: string) => {
    const inner = vi
      .fn<FetchImpl>()
      .mockResolvedValue(new Response(body, { status: 503 }));
    const error = await request(
      transportFor(inner),
      "/api/lighting/override",
    ).catch((caught: unknown) => caught);
    return (error as ApiError).message;
  };

  it("is the reason the controller gave", async () => {
    expect(await refusal("pump control is not running\n")).toBe(
      "pump control is not running",
    );
  });

  it("falls back to the status for an empty, long or markup answer", async () => {
    for (const body of ["", "x".repeat(201), "<html>Bad gateway</html>"]) {
      clocks.forget(baseUrl(device));
      expect(await refusal(body)).toBe("device returned 503");
    }
  });
});

describe("signedHeaders", () => {
  const clockCalls = (outer: ReturnType<typeof vi.fn<FetchImpl>>) =>
    outer.mock.calls.filter(([url]) => url.endsWith("/api/auth/clock"));

  it("signs the target, method and body so the device accepts them", async () => {
    const inner = vi.fn<FetchImpl>().mockImplementation(async () => json({}));
    const transport = transportFor(inner);
    const { headers, nonce } = await signedHeaders(
      transport,
      "post",
      "/api/co2?x=1",
      '{"a":1}',
      false,
    );

    expect(nonce).toHaveLength(16);
    const answer = await transport.fetchImpl(
      "http://10.0.0.2:80/api/co2?x=1",
      { method: "POST", headers, body: '{"a":1}' },
    );
    expect(answer.status).toBe(200);
    expect(
      openResponse(
        deviceResponseKey(device.token),
        nonce,
        new Uint8Array(await answer.arrayBuffer()),
      )?.status,
    ).toBe(200);
  });

  it("reuses the learned clock unless asked to refresh it", async () => {
    const outer = vi.fn(
      sealingDevice(
        vi.fn<FetchImpl>().mockImplementation(async () => json({})),
        device.token,
      ),
    );
    const transport = { device, fetchImpl: outer };

    await signedHeaders(transport, "GET", "/api/a", "", false);
    await signedHeaders(transport, "GET", "/api/a", "", false);
    expect(clockCalls(outer)).toHaveLength(1);

    await signedHeaders(transport, "GET", "/api/a", "", true);
    expect(clockCalls(outer)).toHaveLength(2);
  });
});
