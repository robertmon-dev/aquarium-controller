import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { clocks } from "./clock";
import { baseUrl } from "./config";
import { SseDecoder, streamTelemetry } from "./events";
import { parseAuthorization, responseKey, sealEvent } from "./signing";
import { sealingDevice, TEST_CLOCK } from "./testing";
import { ApiError, type FetchImpl } from "./transport";

const device = { host: "10.0.0.2", port: 80, token: "tok" };
const encoder = new TextEncoder();

const stream = (text: string) =>
  new Response(text, {
    status: 200,
    headers: { "content-type": "text/event-stream" },
  });

const clockAnswer = () =>
  new Response(JSON.stringify(TEST_CLOCK), {
    status: 200,
    headers: { "content-type": "application/json" },
  });

const transportFor = (inner: FetchImpl) => ({
  device,
  fetchImpl: sealingDevice(inner, device.token),
});

const drain = async (
  ...args: Parameters<typeof streamTelemetry>
): Promise<unknown[]> => {
  const seen: unknown[] = [];
  for await (const snapshot of streamTelemetry(...args)) seen.push(snapshot);
  return seen;
};

function liveDevice() {
  const key = responseKey(device.token);
  let nonce: Uint8Array = new Uint8Array();
  let connect: () => void = () => undefined;
  const connected = new Promise<void>((resolve) => (connect = resolve));
  let controller!: ReadableStreamDefaultController<Uint8Array>;
  const state = { cancelled: false };
  const body = new ReadableStream<Uint8Array>({
    start(c) {
      controller = c;
    },
    cancel() {
      state.cancelled = true;
    },
  });

  const fetchImpl: FetchImpl = async (url, init) => {
    if (url.endsWith("/api/auth/clock")) return clockAnswer();
    const auth = parseAuthorization(
      new Headers(init?.headers).get("authorization"),
    );
    nonce = auth!.nonce;
    const signal = init?.signal;
    signal?.addEventListener("abort", () =>
      controller.error(signal.reason as unknown),
    );
    connect();
    return new Response(body, {
      status: 200,
      headers: { "content-type": "text/event-stream" },
    });
  };

  const write = (text: string) => controller.enqueue(encoder.encode(text));
  const seal = (snapshot: unknown, seq: number) =>
    sealEvent(
      key,
      nonce,
      seq,
      encoder.encode(JSON.stringify(snapshot)),
      globalThis.crypto.getRandomValues(new Uint8Array(12)),
    );

  return {
    fetchImpl,
    connected,
    state,
    seal,
    write,
    send(snapshot: unknown, seq: number, name = "telemetry") {
      write(`event:${name}\ndata:${seal(snapshot, seq)}\n\n`);
    },
    keepalive() {
      write(":keepalive\n\n");
    },
    close() {
      controller.close();
    },
  };
}

const settled = (promise: Promise<unknown>) =>
  promise.then(
    (value) => ({ value }),
    (error: unknown) => ({ error }),
  );

beforeEach(() => clocks.forget(baseUrl(device)));
afterEach(() => vi.useRealTimers());

describe("SseDecoder", () => {
  it("decodes a complete event", () => {
    const decoder = new SseDecoder();

    expect(decoder.push('event: telemetry\ndata: {"a":1}\n\n')).toEqual([
      { event: "telemetry", data: '{"a":1}' },
    ]);
  });

  it("buffers a frame split across chunks", () => {
    const decoder = new SseDecoder();

    expect(decoder.push('event: telemetry\ndata: {"a"')).toEqual([]);
    expect(decoder.push(":1}\n\n")).toEqual([
      { event: "telemetry", data: '{"a":1}' },
    ]);
  });

  it("decodes two events arriving in one chunk", () => {
    const decoder = new SseDecoder();

    expect(
      decoder.push(
        "event: telemetry\ndata: 1\n\nevent: telemetry\ndata: 2\n\n",
      ),
    ).toEqual([
      { event: "telemetry", data: "1" },
      { event: "telemetry", data: "2" },
    ]);
  });

  it("joins multi-line data with newlines", () => {
    const decoder = new SseDecoder();

    expect(
      decoder.push("event: telemetry\ndata: line1\ndata: line2\n\n"),
    ).toEqual([{ event: "telemetry", data: "line1\nline2" }]);
  });

  it("ignores keepalive comment lines", () => {
    const decoder = new SseDecoder();

    expect(decoder.push(":keepalive\n\n")).toEqual([]);
  });

  it("tolerates crlf line endings", () => {
    const decoder = new SseDecoder();

    expect(decoder.push("event: telemetry\r\ndata: 1\r\n\r\n")).toEqual([
      { event: "telemetry", data: "1" },
    ]);
  });

  it("rejects a frame that outgrows 32 KiB as malformed", () => {
    const decoder = new SseDecoder();

    expect(decoder.push(`data:${"a".repeat(32 * 1024 - 5)}`)).toEqual([]);
    expect(() => decoder.push("a")).toThrow(
      expect.objectContaining({ kind: "malformed" }),
    );
  });

  it("defaults the event name to message when absent", () => {
    const decoder = new SseDecoder();

    expect(decoder.push("data: 1\n\n")).toEqual([
      { event: "message", data: "1" },
    ]);
  });
});

describe("streamTelemetry", () => {
  it("signs the request and yields decrypted snapshots in order", async () => {
    const inner = vi.fn<FetchImpl>().mockResolvedValue(
      stream(
        'event:telemetry\ndata:{"n":1}\n\n:keepalive\n\n' +
          'event:telemetry\ndata:{"n":2}\n\n',
      ),
    );
    const controller = new AbortController();

    await expect(
      drain(transportFor(inner), controller.signal),
    ).resolves.toEqual([{ n: 1 }, { n: 2 }]);

    const [url, init] = inner.mock.calls[0]!;
    expect(url).toBe("http://10.0.0.2:80/api/events");
    expect(new Headers(init?.headers).get("authorization")).toMatch(/^AQ1 /);
    expect(init?.signal).toBe(controller.signal);
  });

  it("skips a decrypted telemetry event whose data is not json", async () => {
    const inner = vi.fn<FetchImpl>().mockResolvedValue(
      stream(
        "event:telemetry\ndata:not-json\n\n" +
          'event:telemetry\ndata:{"n":5}\n\n',
      ),
    );

    await expect(drain(transportFor(inner))).resolves.toEqual([{ n: 5 }]);
  });

  it("stops with malformed when an event is not sealed", async () => {
    const fetchImpl = vi.fn<FetchImpl>(async (url) =>
      url.endsWith("/api/auth/clock")
        ? clockAnswer()
        : stream('event:telemetry\ndata:{"n":1}\n\n'),
    );

    await expect(drain({ device, fetchImpl })).rejects.toMatchObject({
      kind: "malformed",
    });
  });

  it("throws unauthorized when the device refuses in plain", async () => {
    const fetchImpl = vi.fn<FetchImpl>(async (url) =>
      url.endsWith("/api/auth/clock")
        ? clockAnswer()
        : new Response("unauthorized\n", { status: 401 }),
    );

    await expect(drain({ device, fetchImpl })).rejects.toMatchObject({
      kind: "unauthorized",
    });
  });

  it("maps a sealed 403 to forbidden", async () => {
    const inner = vi
      .fn<FetchImpl>()
      .mockResolvedValue(new Response("read only\n", { status: 403 }));

    await expect(drain(transportFor(inner))).rejects.toMatchObject({
      kind: "forbidden",
      status: 403,
    });
  });

  it("maps a sealed refusal to a status error with its reason", async () => {
    const inner = vi
      .fn<FetchImpl>()
      .mockResolvedValue(new Response("too many streams\n", { status: 503 }));

    await expect(drain(transportFor(inner))).rejects.toMatchObject({
      kind: "status",
      status: 503,
      message: "too many streams",
    });
  });

  it("rejects an unsealed refusal as malformed", async () => {
    const fetchImpl = vi.fn<FetchImpl>(async (url) =>
      url.endsWith("/api/auth/clock")
        ? clockAnswer()
        : new Response("too many streams\n", { status: 503 }),
    );

    await expect(drain({ device, fetchImpl })).rejects.toMatchObject({
      kind: "malformed",
    });
  });

  it("rejects a sealed success that is not an event stream", async () => {
    const inner = vi
      .fn<FetchImpl>()
      .mockResolvedValue(new Response("{}", { status: 200 }));

    await expect(drain(transportFor(inner))).rejects.toMatchObject({
      kind: "malformed",
    });
  });
});

describe("streamTelemetry over a live stream", () => {
  beforeEach(() => {
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
  });

  const open = (live: ReturnType<typeof liveDevice>, staleAfterMs = 1_000) =>
    streamTelemetry({ device, fetchImpl: live.fetchImpl }, undefined, {
      staleAfterMs,
    });

  it("decodes a frame split across reads in the middle of a line", async () => {
    const live = liveDevice();
    const iterator = open(live);
    const first = iterator.next();
    await live.connected;

    const sealed = live.seal({ n: 1 }, 0);
    live.write(`event:telem`);
    live.write(`etry\ndata:${sealed.slice(0, 10)}`);
    live.write(`${sealed.slice(10)}\n\n`);

    expect(await first).toEqual({ value: { n: 1 }, done: false });
  });

  it("ends cleanly when the device closes the stream", async () => {
    const live = liveDevice();
    const iterator = open(live);
    const first = iterator.next();
    await live.connected;
    live.send({ n: 1 }, 0);
    await first;

    const next = iterator.next();
    live.close();

    expect(await next).toEqual({ value: undefined, done: true });
    expect(vi.getTimerCount()).toBe(0);
  });

  it("stops with malformed when an event arrives out of sequence", async () => {
    const live = liveDevice();
    const first = settled(open(live).next());
    await live.connected;

    live.send({ n: 2 }, 1);

    expect(await first).toMatchObject({ error: { kind: "malformed" } });
    expect(live.state.cancelled).toBe(true);
    expect(vi.getTimerCount()).toBe(0);
  });

  it("stops with malformed when a sealed frame is tampered with", async () => {
    const live = liveDevice();
    const first = settled(open(live).next());
    await live.connected;

    const sealed = live.seal({ n: 1 }, 0);
    const flipped = sealed[20] === "A" ? "B" : "A";
    live.write(
      `event:telemetry\ndata:${sealed.slice(0, 20)}${flipped}` +
        `${sealed.slice(21)}\n\n`,
    );

    expect(await first).toMatchObject({ error: { kind: "malformed" } });
    expect(vi.getTimerCount()).toBe(0);
  });

  it("stops with malformed when a sealed frame is renamed", async () => {
    const live = liveDevice();
    const first = settled(open(live).next());
    await live.connected;

    live.send({ n: 1 }, 0, "other");

    expect(await first).toMatchObject({ error: { kind: "malformed" } });
    expect(live.state.cancelled).toBe(true);
    expect(vi.getTimerCount()).toBe(0);
  });

  it("stops with malformed when a frame outgrows the buffer", async () => {
    const live = liveDevice();
    const first = settled(open(live).next());
    await live.connected;

    live.write(`event:telemetry\ndata:${"A".repeat(33 * 1024)}`);

    expect(await first).toMatchObject({ error: { kind: "malformed" } });
    expect(live.state.cancelled).toBe(true);
    expect(vi.getTimerCount()).toBe(0);
  });

  it("lets an abort mid-stream surface as an abort", async () => {
    const live = liveDevice();
    const controller = new AbortController();
    const iterator = streamTelemetry(
      { device, fetchImpl: live.fetchImpl },
      controller.signal,
    );
    const first = iterator.next();
    await live.connected;
    live.send({ n: 1 }, 0);
    await first;

    const next = settled(iterator.next());
    controller.abort();

    const outcome = await next;
    expect(outcome).toMatchObject({ error: { name: "AbortError" } });
    expect((outcome as { error: unknown }).error).not.toBeInstanceOf(ApiError);
    expect(vi.getTimerCount()).toBe(0);
  });

  it("lets an abort before the answer surface as an abort", async () => {
    const controller = new AbortController();
    const fetchImpl: FetchImpl = async (url, init) => {
      if (url.endsWith("/api/auth/clock")) return clockAnswer();
      controller.abort();
      throw init?.signal?.reason;
    };

    const outcome = await settled(
      streamTelemetry({ device, fetchImpl }, controller.signal).next(),
    );

    expect(outcome).toMatchObject({ error: { name: "AbortError" } });
    expect((outcome as { error: unknown }).error).not.toBeInstanceOf(ApiError);
  });

  it("ends with a transport error when only keepalives arrive", async () => {
    const live = liveDevice();
    const iterator = streamTelemetry(
      { device, fetchImpl: live.fetchImpl },
      undefined,
      { staleAfterMs: 1_000 },
    );
    const first = iterator.next();
    await live.connected;
    live.send({ n: 1 }, 0);
    expect(await first).toEqual({ value: { n: 1 }, done: false });

    const next = settled(iterator.next());
    await vi.advanceTimersByTimeAsync(600);
    live.keepalive();
    await vi.advanceTimersByTimeAsync(399);
    live.keepalive();
    await vi.advanceTimersByTimeAsync(1);

    expect(await next).toMatchObject({ error: { kind: "transport" } });
    expect(live.state.cancelled).toBe(true);
    expect(vi.getTimerCount()).toBe(0);
  });

  it("restarts the deadline on every opened event", async () => {
    const live = liveDevice();
    const iterator = streamTelemetry(
      { device, fetchImpl: live.fetchImpl },
      undefined,
      { staleAfterMs: 1_000 },
    );
    const first = iterator.next();
    await live.connected;
    live.send({ n: 1 }, 0);
    await first;

    await vi.advanceTimersByTimeAsync(900);
    const second = iterator.next();
    live.send({ n: 2 }, 1);
    expect(await second).toEqual({ value: { n: 2 }, done: false });

    let outcome: unknown = "pending";
    const third = iterator.next().then(
      () => (outcome = "yielded"),
      (error: unknown) => (outcome = error),
    );
    await vi.advanceTimersByTimeAsync(999);
    expect(outcome).toBe("pending");
    await vi.advanceTimersByTimeAsync(1);
    await third;
    expect(outcome).toMatchObject({ kind: "transport" });
  });

  it("gives up after 15 seconds by default", async () => {
    const live = liveDevice();
    let outcome: unknown = "pending";
    const first = streamTelemetry({ device, fetchImpl: live.fetchImpl })
      .next()
      .then(
        () => (outcome = "yielded"),
        (error: unknown) => (outcome = error),
      );
    await live.connected;

    await vi.advanceTimersByTimeAsync(14_999);
    expect(outcome).toBe("pending");
    await vi.advanceTimersByTimeAsync(1);
    await first;
    expect(outcome).toMatchObject({ kind: "transport" });
  });

  it("cancels the body and the deadline when the consumer stops", async () => {
    const live = liveDevice();
    const iterator = streamTelemetry({ device, fetchImpl: live.fetchImpl });
    const first = iterator.next();
    await live.connected;
    live.send({ n: 1 }, 0);
    await first;

    await iterator.return(undefined);

    expect(live.state.cancelled).toBe(true);
    expect(vi.getTimerCount()).toBe(0);
  });
});
