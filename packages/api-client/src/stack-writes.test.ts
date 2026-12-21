import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { clocks } from "./clock";
import { parseAuthorization, signRequest } from "./signing";
import {
  MissingIronVoxTokenError,
  signedStackWrite,
  STACK_CLOCK_PATH,
} from "./stack-writes";
import { signedStack, TEST_CLOCK } from "./testing";

const EMPTY_DIGEST =
  "sha-256=e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";

const clockAnswer = () => Response.json(TEST_CLOCK);

function stubStack(writes: (() => Response)[] = []) {
  const fetchMock = vi.fn<typeof fetch>(async (input) => {
    if (String(input).endsWith(STACK_CLOCK_PATH)) return clockAnswer();
    return (writes.shift() ?? (() => Response.json({})))();
  });
  vi.stubGlobal("fetch", fetchMock);
  const calls = () =>
    fetchMock.mock.calls.map(([url, init]) => ({
      url: String(url),
      init: init ?? {},
      headers: new Headers(init?.headers),
    }));
  return {
    clockCalls: () =>
      calls().filter(({ url }) => url.endsWith(STACK_CLOCK_PATH)),
    writeCalls: () =>
      calls().filter(({ url }) => !url.endsWith(STACK_CLOCK_PATH)),
  };
}

beforeEach(() => {
  clocks.forget(STACK_CLOCK_PATH);
  clocks.forget(`http://stack:8080${STACK_CLOCK_PATH}`);
});
afterEach(() => vi.unstubAllGlobals());

describe("signedStackWrite", () => {
  it("refuses to write without a token", async () => {
    const stack = stubStack();
    await expect(
      signedStackWrite("", undefined, "PATCH", "/iron-vox/x", "{}"),
    ).rejects.toBeInstanceOf(MissingIronVoxTokenError);
    await expect(
      signedStackWrite("", "", "PATCH", "/iron-vox/x", "{}"),
    ).rejects.toBeInstanceOf(MissingIronVoxTokenError);
    expect(stack.clockCalls()).toHaveLength(0);
    expect(stack.writeCalls()).toHaveLength(0);
  });

  it("signs the write against the iron-vox clock", async () => {
    const stack = stubStack();
    const body = '{"a":1}';
    const response = await signedStackWrite(
      "",
      "ivt",
      "patch",
      "/iron-vox/settings/notifications",
      body,
    );
    expect(response.status).toBe(200);
    expect(stack.clockCalls().map(({ url }) => url)).toEqual([
      STACK_CLOCK_PATH,
    ]);
    const [write] = stack.writeCalls();
    expect(write?.url).toBe("/iron-vox/settings/notifications");
    expect(write?.init.method).toBe("PATCH");
    expect(write?.init.redirect).toBe("error");
    expect(write?.init.body).toBe(body);
    expect(write?.headers.get("content-type")).toBe("application/json");
    const header = write?.headers.get("authorization");
    const auth = parseAuthorization(header);
    expect(auth?.boot).toBe(TEST_CLOCK.boot);
    const expected = signRequest("ivt", {
      method: "PATCH",
      target: "/iron-vox/settings/notifications",
      boot: auth!.boot,
      ts: auth!.ts,
      nonce: auth!.nonce,
      body: new TextEncoder().encode(body),
    });
    expect(header).toBe(expected.authorization);
    expect(write?.headers.get("content-digest")).toBe(expected.contentDigest);
  });

  it("signs the path and query, not the stack origin", async () => {
    const stack = stubStack();
    await signedStackWrite(
      "http://stack:8080",
      "ivt",
      "DELETE",
      "/iron-vox/push/subscriptions?x=1",
      "{}",
    );
    expect(stack.clockCalls().map(({ url }) => url)).toEqual([
      `http://stack:8080${STACK_CLOCK_PATH}`,
    ]);
    const [write] = stack.writeCalls();
    expect(write?.url).toBe(
      "http://stack:8080/iron-vox/push/subscriptions?x=1",
    );
    const auth = parseAuthorization(write?.headers.get("authorization"));
    const expected = signRequest("ivt", {
      method: "DELETE",
      target: "/iron-vox/push/subscriptions?x=1",
      boot: auth!.boot,
      ts: auth!.ts,
      nonce: auth!.nonce,
      body: new TextEncoder().encode("{}"),
    });
    expect(write?.headers.get("authorization")).toBe(expected.authorization);
  });

  it("digests an empty body for a bodiless write", async () => {
    const stack = stubStack();
    await signedStackWrite("", "ivt", "POST", "/iron-vox/incidents/read-all");
    const [write] = stack.writeCalls();
    expect(write?.init.body).toBeUndefined();
    expect(write?.headers.get("content-digest")).toBe(EMPTY_DIGEST);
    expect(write?.headers.has("content-type")).toBe(false);
  });

  it("asks the iron-vox clock once and reuses it", async () => {
    const stack = stubStack();
    await signedStackWrite("", "ivt", "POST", "/iron-vox/incidents/read-all");
    await signedStackWrite("", "ivt", "POST", "/iron-vox/incidents/read-all");
    expect(stack.clockCalls()).toHaveLength(1);
    const nonces = stack
      .writeCalls()
      .map(({ headers }) => parseAuthorization(headers.get("authorization")))
      .map((auth) => auth?.nonce.join(","));
    expect(new Set(nonces).size).toBe(2);
  });

  it("refreshes the clock and retries with a fresh nonce on stale", async () => {
    const stack = stubStack([
      () => new Response("stale\n", { status: 401 }),
      () => Response.json({}),
    ]);
    const response = await signedStackWrite(
      "",
      "ivt",
      "POST",
      "/iron-vox/incidents/read-all",
    );
    expect(response.status).toBe(200);
    expect(stack.clockCalls()).toHaveLength(2);
    const nonces = stack
      .writeCalls()
      .map(({ headers }) => parseAuthorization(headers.get("authorization")))
      .map((auth) => auth?.nonce.join(","));
    expect(nonces).toHaveLength(2);
    expect(nonces[0]).not.toBe(nonces[1]);
  });

  it("gives up after one stale retry", async () => {
    const stack = stubStack([
      () => new Response("stale\n", { status: 401 }),
      () => new Response("stale\n", { status: 401 }),
      () => Response.json({}),
    ]);
    const response = await signedStackWrite(
      "",
      "ivt",
      "POST",
      "/iron-vox/incidents/read-all",
    );
    expect(response.status).toBe(401);
    expect(stack.writeCalls()).toHaveLength(2);
  });

  it.each(["unauthorized\n", "replayed\n", ""])(
    "does not retry a %j refusal",
    async (reason) => {
      const stack = stubStack([
        () => new Response(reason, { status: 401 }),
        () => Response.json({}),
      ]);
      const response = await signedStackWrite(
        "",
        "ivt",
        "PATCH",
        "/iron-vox/incidents/7",
        "{}",
      );
      expect(response.status).toBe(401);
      expect(stack.writeCalls()).toHaveLength(1);
    },
  );

  it("fails when the iron-vox clock does not answer", async () => {
    vi.stubGlobal(
      "fetch",
      vi.fn(async () => new Response("gone", { status: 502 })),
    );
    await expect(
      signedStackWrite("", "ivt", "POST", "/iron-vox/incidents/read-all"),
    ).rejects.toThrow("502");
  });

  it("fails cleanly when the clock answers with a page", async () => {
    const fetchMock = vi.fn(
      async () =>
        new Response("<!doctype html><html></html>", {
          headers: { "content-type": "text/html" },
        }),
    );
    vi.stubGlobal("fetch", fetchMock);
    const writing = signedStackWrite(
      "",
      "ivt",
      "POST",
      "/iron-vox/incidents/read-all",
    );
    await expect(writing).rejects.toThrow("Iron Vox clock is not JSON");
    await expect(writing).rejects.not.toBeInstanceOf(SyntaxError);
    expect(clocks.read(STACK_CLOCK_PATH)).toBeNull();
    expect(fetchMock).toHaveBeenCalledTimes(1);
  });

  it("stops reading an oversized clock answer", async () => {
    vi.stubGlobal(
      "fetch",
      vi.fn(async () => new Response(" ".repeat(64 * 1024))),
    );
    await expect(
      signedStackWrite("", "ivt", "POST", "/iron-vox/incidents/read-all"),
    ).rejects.toThrow("Iron Vox clock answer is unreadable");
  });

  it("does not trust a malformed clock", async () => {
    const fetchMock = vi.fn(async () =>
      Response.json({ boot: "nope", now: 1 }),
    );
    vi.stubGlobal("fetch", fetchMock);
    await expect(
      signedStackWrite("", "ivt", "POST", "/iron-vox/incidents/read-all"),
    ).rejects.toThrow();
    expect(clocks.read(STACK_CLOCK_PATH)).toBeNull();
    expect(fetchMock).toHaveBeenCalledTimes(1);
  });
});

describe("signedStack", () => {
  it("accepts a signed write and refuses a forged one", async () => {
    const inner = vi.fn(async () => Response.json({ ok: true }));
    const stack = signedStack(inner, "ivt");
    vi.stubGlobal("fetch", stack);
    const signed = await signedStackWrite(
      "",
      "ivt",
      "PATCH",
      "/iron-vox/incidents/7",
      "{}",
    );
    expect(signed.status).toBe(200);
    clocks.forget(STACK_CLOCK_PATH);
    const forged = await signedStackWrite(
      "",
      "other",
      "PATCH",
      "/iron-vox/incidents/7",
      "{}",
    );
    expect(forged.status).toBe(401);
    expect(inner).toHaveBeenCalledTimes(1);
  });

  it("refuses a body that does not match its digest", async () => {
    const inner = vi.fn(async () => Response.json({ ok: true }));
    const stack = signedStack(inner, "ivt");
    vi.stubGlobal(
      "fetch",
      async (url: string, init?: RequestInit) =>
        stack(url, init?.body ? { ...init, body: '{"x":2}' } : init),
    );
    const response = await signedStackWrite(
      "",
      "ivt",
      "PATCH",
      "/iron-vox/incidents/7",
      '{"x":1}',
    );
    expect(response.status).toBe(400);
    expect(inner).not.toHaveBeenCalled();
  });

  it("lets reads through unsigned", async () => {
    const inner = vi.fn(async () => Response.json([]));
    const read = await signedStack(inner, "ivt")("/iron-vox/incidents");
    expect(read.status).toBe(200);
  });
});
