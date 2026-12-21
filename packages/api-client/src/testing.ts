import { sha256 } from "@noble/hashes/sha2.js";
import { hmac } from "@noble/hashes/hmac.js";
import { bytesToHex, utf8ToBytes } from "@noble/hashes/utils.js";
import { CLOCK_PATH } from "./clock";
import {
  canonical,
  parseAuthorization,
  responseKey,
  sealEvent,
  sealResponse,
  signRequest,
} from "./signing";
import { STACK_CLOCK_PATH } from "./stack-writes";
import type { FetchImpl } from "./transport";

export const TEST_CLOCK = { boot: "0001020304050607", now: 100 };

const WINDOW_S = 30;
const BODYLESS = new Set([204, 205, 304]);
const encoder = new TextEncoder();

const sealNonce = () => globalThis.crypto.getRandomValues(new Uint8Array(12));

const wireStatus = (status: number) =>
  status < 200 || BODYLESS.has(status) ? 200 : status;

const refuse = () => new Response("unauthorized\n", { status: 401 });

function sealed(
  key: Uint8Array,
  nonce: Uint8Array,
  status: number,
  body: Uint8Array,
): Response {
  const frame = sealResponse(key, nonce, status, body, sealNonce());
  return new Response(frame.slice().buffer, {
    status: wireStatus(status),
    headers: { "content-type": "application/octet-stream" },
  });
}

async function sealStream(
  answer: Response,
  key: Uint8Array,
  nonce: Uint8Array,
): Promise<Response> {
  let seq = 0;
  const text = (await answer.text())
    .split("\n")
    .map((line) =>
      line.startsWith("data:")
        ? `data:${sealEvent(
            key,
            nonce,
            seq++,
            encoder.encode(line.slice(5).trimStart()),
            sealNonce(),
          )}`
        : line,
    )
    .join("\n");
  return new Response(text, {
    status: answer.status,
    headers: { "content-type": "text/event-stream" },
  });
}

export function sealingDevice(inner: FetchImpl, key: string): FetchImpl {
  const sealKey = responseKey(key);
  const startedS = Date.now() / 1000;
  const seen = new Set<string>();

  return async (url, init) => {
    if (url.endsWith(CLOCK_PATH)) {
      const now = TEST_CLOCK.now + Math.round(Date.now() / 1000 - startedS);
      return new Response(JSON.stringify({ ...TEST_CLOCK, now }), {
        status: 200,
        headers: { "content-type": "application/json" },
      });
    }

    const headers = new Headers(init?.headers);
    const auth = parseAuthorization(headers.get("authorization"));
    if (!auth) return refuse();

    const body = encoder.encode(
      typeof init?.body === "string" ? init.body : "",
    );
    const digest = `sha-256=${bytesToHex(sha256(body))}`;
    if (headers.get("content-digest") !== digest) return refuse();

    const { pathname, search } = new URL(url);
    const expected = signRequest(key, {
      method: init?.method ?? "GET",
      target: `${pathname}${search}`,
      boot: auth.boot,
      ts: auth.ts,
      nonce: auth.nonce,
      body,
    });
    if (headers.get("authorization") !== expected.authorization) {
      return refuse();
    }

    const now = TEST_CLOCK.now + (Date.now() / 1000 - startedS);
    if (auth.boot !== TEST_CLOCK.boot || Math.abs(now - auth.ts) > WINDOW_S) {
      return sealed(sealKey, auth.nonce, 401, encoder.encode("stale\n"));
    }

    const nonce = bytesToHex(auth.nonce);
    if (seen.has(nonce)) {
      return sealed(sealKey, auth.nonce, 401, encoder.encode("replayed\n"));
    }
    seen.add(nonce);

    const answer = await inner(url, init);
    if (answer.headers.get("content-type")?.startsWith("text/event-stream")) {
      return sealStream(answer, sealKey, auth.nonce);
    }
    const plain = new Uint8Array(await answer.arrayBuffer());
    return sealed(sealKey, auth.nonce, answer.status, plain);
  };
}

const READS = new Set(["GET", "HEAD", "OPTIONS"]);

export function signedStack(inner: FetchImpl, key: string): FetchImpl {
  const startedS = Date.now() / 1000;
  const seen = new Set<string>();
  const plain = (reason: string) =>
    new Response(`${reason}\n`, { status: 401 });

  return async (url, init) => {
    if (url.endsWith(STACK_CLOCK_PATH)) {
      const now = TEST_CLOCK.now + Math.round(Date.now() / 1000 - startedS);
      return Response.json({ ...TEST_CLOCK, now });
    }
    const method = init?.method ?? "GET";
    if (READS.has(method)) return inner(url, init);

    const headers = new Headers(init?.headers);
    const auth = parseAuthorization(headers.get("authorization"));
    const claimed = headers
      .get("content-digest")
      ?.match(/^sha-256=([0-9a-f]{64})$/)?.[1];
    if (!auth || !claimed) return plain("unauthorized");
    const { pathname, search } = new URL(url, "http://localhost");
    const text = canonical({
      method,
      target: `${pathname}${search}`,
      boot: auth.boot,
      ts: auth.ts,
      nonce: auth.nonce,
      digest: claimed,
    });
    const sig = bytesToHex(hmac(sha256, utf8ToBytes(key), utf8ToBytes(text)));
    if (sig !== auth.sig) return plain("unauthorized");
    const now = TEST_CLOCK.now + (Date.now() / 1000 - startedS);
    if (auth.boot !== TEST_CLOCK.boot || Math.abs(now - auth.ts) > WINDOW_S) {
      return plain("stale");
    }
    const body = encoder.encode(
      typeof init?.body === "string" ? init.body : "",
    );
    if (bytesToHex(sha256(body)) !== claimed) {
      return new Response("body does not match Content-Digest\n", {
        status: 400,
      });
    }
    const nonce = bytesToHex(auth.nonce);
    if (seen.has(nonce)) return plain("replayed");
    seen.add(nonce);
    return inner(url, init);
  };
}
