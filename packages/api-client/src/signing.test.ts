import { chacha20poly1305 } from "@noble/ciphers/chacha.js";
import { bytesToHex, hexToBytes, utf8ToBytes } from "@noble/hashes/utils.js";
import { afterEach, describe, expect, it, vi } from "vitest";
import vectors from "../../../crates/request-signing/tests/vectors.json";
import {
  canonical,
  openEvent,
  openResponse,
  parseAuthorization,
  randomBytes,
  responseKey,
  sealEvent,
  sealResponse,
  setRandomSource,
  signRequest,
} from "./signing";

const nonce = hexToBytes(vectors.nonce);
const toSign = {
  method: vectors.method,
  target: vectors.target,
  boot: vectors.boot,
  ts: vectors.ts,
  nonce,
  body: utf8ToBytes(vectors.body),
};

const getNonce = hexToBytes(vectors.get.nonce);
const getToSign = {
  method: vectors.get.method,
  target: vectors.get.target,
  boot: vectors.get.boot,
  ts: vectors.get.ts,
  nonce: getNonce,
  body: utf8ToBytes(vectors.get.body),
};

function authorization(
  overrides: Partial<Record<"boot" | "ts" | "nonce" | "sig", string>>,
): string {
  const fields = {
    boot: vectors.boot,
    ts: "1",
    nonce: vectors.nonce,
    sig: vectors.sig,
    ...overrides,
  };
  return `AQ1 boot=${fields.boot}, ts=${fields.ts}, nonce=${fields.nonce}, sig=${fields.sig}`;
}

describe("AQ1 signing", () => {
  it("builds the canonical string of the shared vector", () => {
    expect(canonical({ ...toSign, digest: vectors.digest })).toBe(
      vectors.canonical,
    );
  });

  it("signs the shared vector", () => {
    expect(signRequest(vectors.key, toSign)).toEqual({
      authorization: vectors.authorization,
      contentDigest: vectors.content_digest,
    });
  });

  it("parses the vector's authorization header", () => {
    expect(parseAuthorization(vectors.authorization)).toEqual({
      boot: vectors.boot,
      ts: vectors.ts,
      nonce,
      sig: vectors.sig,
    });
    expect(parseAuthorization("Bearer tok")).toBeNull();
    expect(
      parseAuthorization("AQ1 boot=zz, ts=1, nonce=00, sig=00"),
    ).toBeNull();
  });

  it("derives the vector's response key", () => {
    expect(bytesToHex(responseKey(vectors.key))).toBe(vectors.response_key);
  });

  it("seals and opens the vector's response", () => {
    const key = responseKey(vectors.key);
    const sealed = sealResponse(
      key,
      nonce,
      vectors.response.status,
      utf8ToBytes(vectors.response.body),
      hexToBytes(vectors.response.seal_nonce),
    );
    expect(bytesToHex(sealed)).toBe(vectors.response.sealed);
    const opened = openResponse(key, nonce, sealed);
    expect(opened?.status).toBe(200);
    expect(new TextDecoder().decode(opened?.body)).toBe(vectors.response.body);
  });

  it("refuses a response for another request or after tampering", () => {
    const key = responseKey(vectors.key);
    const sealed = hexToBytes(vectors.response.sealed);
    expect(openResponse(key, new Uint8Array(16), sealed)).toBeNull();
    const tampered = sealed.slice();
    tampered[tampered.length - 1] = (tampered[tampered.length - 1] ?? 0) ^ 1;
    expect(openResponse(key, nonce, tampered)).toBeNull();
    expect(openResponse(key, nonce, sealed.subarray(0, 10))).toBeNull();
  });

  it("seals and opens the vector's event, bound to its sequence", () => {
    const key = responseKey(vectors.key);
    const data = sealEvent(
      key,
      nonce,
      vectors.event.seq,
      utf8ToBytes(vectors.event.data),
      hexToBytes(vectors.event.seal_nonce),
    );
    expect(data).toBe(vectors.event.sealed_base64);
    const opened = openEvent(key, nonce, vectors.event.seq, data);
    expect(opened && new TextDecoder().decode(opened)).toBe(vectors.event.data);
    expect(openEvent(key, nonce, vectors.event.seq + 1, data)).toBeNull();
    expect(openEvent(key, nonce, 0, "not base64!")).toBeNull();
  });
});

describe("AQ1 signing, GET vector", () => {
  it("keeps the query verbatim in the canonical string", () => {
    expect(vectors.get.target).toContain("?since=0&x=%7E");
    expect(canonical({ ...getToSign, digest: vectors.get.digest })).toBe(
      vectors.get.canonical,
    );
  });

  it("signs an empty body at the largest timestamp", () => {
    expect(getToSign.body.length).toBe(0);
    expect(getToSign.ts).toBe(4294967295);
    expect(signRequest(vectors.key, getToSign)).toEqual({
      authorization: vectors.get.authorization,
      contentDigest: vectors.get.content_digest,
    });
  });

  it("parses its authorization header", () => {
    expect(parseAuthorization(vectors.get.authorization)).toEqual({
      boot: vectors.get.boot,
      ts: 4294967295,
      nonce: getNonce,
      sig: vectors.get.sig,
    });
  });

  it("seals and opens its empty 204 response", () => {
    const key = responseKey(vectors.key);
    const sealed = sealResponse(
      key,
      getNonce,
      vectors.get.response.status,
      utf8ToBytes(vectors.get.response.body),
      hexToBytes(vectors.get.response.seal_nonce),
    );
    expect(bytesToHex(sealed)).toBe(vectors.get.response.sealed);
    const opened = openResponse(key, getNonce, sealed);
    expect(opened?.status).toBe(204);
    expect(opened?.body.length).toBe(0);
  });
});

describe("AQ1 authorization parser strictness", () => {
  it("accepts the u32 bounds", () => {
    expect(parseAuthorization(authorization({ ts: "0" }))?.ts).toBe(0);
    expect(parseAuthorization(authorization({ ts: "4294967295" }))?.ts).toBe(
      4294967295,
    );
  });

  it("rejects a timestamp outside u32 or not a plain decimal", () => {
    for (const ts of [
      "-1",
      "4294967296",
      "1.5",
      "",
      "1e3",
      "0x10",
      "+1",
      " 1",
    ]) {
      expect(parseAuthorization(authorization({ ts }))).toBeNull();
    }
  });

  it("rejects malformed hex fields", () => {
    expect(
      parseAuthorization(authorization({ nonce: vectors.nonce.slice(2) })),
    ).toBeNull();
    expect(
      parseAuthorization(authorization({ nonce: `${vectors.nonce}00` })),
    ).toBeNull();
    expect(
      parseAuthorization(authorization({ nonce: vectors.nonce.toUpperCase() })),
    ).toBeNull();
    expect(
      parseAuthorization(authorization({ boot: "00010203040506AB" })),
    ).toBeNull();
    expect(
      parseAuthorization(authorization({ boot: vectors.boot.slice(2) })),
    ).toBeNull();
    expect(
      parseAuthorization(authorization({ sig: vectors.sig.slice(2) })),
    ).toBeNull();
    expect(
      parseAuthorization(authorization({ sig: vectors.sig.toUpperCase() })),
    ).toBeNull();
    expect(
      parseAuthorization(authorization({ sig: `${vectors.sig}00` })),
    ).toBeNull();
  });

  it("rejects missing, repeated and unknown fields", () => {
    const { boot, nonce: n, sig } = vectors;
    expect(parseAuthorization(`AQ1 boot=${boot}, ts=1, nonce=${n}`)).toBeNull();
    expect(
      parseAuthorization(
        `AQ1 boot=${boot}, ts=1, ts=2, nonce=${n}, sig=${sig}`,
      ),
    ).toBeNull();
    expect(
      parseAuthorization(
        `AQ1 boot=${boot}, ts=1, nonce=${n}, sig=${sig}, extra=1`,
      ),
    ).toBeNull();
    expect(
      parseAuthorization(`AQ1 boot=${boot}, ts=1, nonce=${n}, sig`),
    ).toBeNull();
  });

  it("rejects a wrong scheme or separator", () => {
    expect(
      parseAuthorization(vectors.authorization.replace("AQ1 ", "AQ2 ")),
    ).toBeNull();
    expect(
      parseAuthorization(vectors.authorization.replace("AQ1 ", "AQ1")),
    ).toBeNull();
    expect(
      parseAuthorization(vectors.authorization.replace("AQ1 ", "aq1 ")),
    ).toBeNull();
    expect(parseAuthorization(null)).toBeNull();
    expect(parseAuthorization(undefined)).toBeNull();
  });

  it("accepts any field order like the device parser", () => {
    const { boot, nonce: n, sig } = vectors;
    expect(
      parseAuthorization(`AQ1 sig=${sig},nonce=${n},ts=7,boot=${boot}`)?.ts,
    ).toBe(7);
  });
});

describe("AQ1 input validation", () => {
  it("rejects a timestamp outside u32 when signing", () => {
    for (const ts of [
      -1,
      4294967296,
      1.5,
      Number.NaN,
      Number.POSITIVE_INFINITY,
    ]) {
      expect(() => signRequest(vectors.key, { ...toSign, ts })).toThrow(
        RangeError,
      );
    }
  });

  it("rejects a nonce that is not 16 bytes when signing", () => {
    expect(() =>
      signRequest(vectors.key, { ...toSign, nonce: nonce.subarray(1) }),
    ).toThrow(RangeError);
    expect(() =>
      signRequest(vectors.key, { ...toSign, nonce: new Uint8Array(17) }),
    ).toThrow(RangeError);
  });

  it("rejects a malformed boot id when signing", () => {
    for (const boot of [
      "",
      "0001020304050607a",
      "00010203040506AB",
      "000102030405060g",
    ]) {
      expect(() => signRequest(vectors.key, { ...toSign, boot })).toThrow(
        RangeError,
      );
    }
  });

  it("rejects an empty key", () => {
    expect(() => signRequest("", toSign)).toThrow("key must not be empty");
    expect(() => responseKey("")).toThrow("key must not be empty");
  });

  it("refuses to seal an event with a sequence outside u32", () => {
    const key = responseKey(vectors.key);
    const sealNonce = hexToBytes(vectors.event.seal_nonce);
    for (const seq of [2 ** 32, 3.9, -1, Number.NaN]) {
      expect(() =>
        sealEvent(key, nonce, seq, new Uint8Array(0), sealNonce),
      ).toThrow(RangeError);
    }
    expect(() =>
      sealEvent(key, nonce, 2 ** 32 - 1, new Uint8Array(0), sealNonce),
    ).not.toThrow();
  });

  it("refuses to open an event with a sequence outside u32", () => {
    const key = responseKey(vectors.key);
    for (const seq of [2 ** 32, 3.9, -1, Number.NaN]) {
      expect(
        openEvent(key, nonce, seq, vectors.event.sealed_base64),
      ).toBeNull();
    }
  });

  it("refuses to seal a status outside 0..65535", () => {
    const key = responseKey(vectors.key);
    const sealNonce = hexToBytes(vectors.response.seal_nonce);
    for (const status of [-1, 65536, 200.5, Number.NaN]) {
      expect(() =>
        sealResponse(key, nonce, status, new Uint8Array(0), sealNonce),
      ).toThrow(RangeError);
    }
    expect(() =>
      sealResponse(key, nonce, 65535, new Uint8Array(0), sealNonce),
    ).not.toThrow();
  });

  it("throws on a response key of the wrong length instead of reporting a bad frame", () => {
    const sealed = hexToBytes(vectors.response.sealed);
    expect(() => openResponse(new Uint8Array(16), nonce, sealed)).toThrow(
      RangeError,
    );
    expect(() =>
      openEvent(
        new Uint8Array(16),
        nonce,
        vectors.event.seq,
        vectors.event.sealed_base64,
      ),
    ).toThrow(RangeError);
  });
});

describe("AQ1 opened frames", () => {
  it("returns a status-only response as an empty body with its own buffer", () => {
    const key = responseKey(vectors.key);
    const opened = openResponse(
      key,
      getNonce,
      hexToBytes(vectors.get.response.sealed),
    );
    expect(opened?.status).toBe(204);
    expect(opened?.body.length).toBe(0);
    expect(opened?.body.buffer.byteLength).toBe(0);
  });

  it("copies the body so its buffer does not carry the status bytes", () => {
    const key = responseKey(vectors.key);
    const opened = openResponse(
      key,
      nonce,
      hexToBytes(vectors.response.sealed),
    );
    expect(opened?.body.byteOffset).toBe(0);
    expect(opened?.body.buffer.byteLength).toBe(opened?.body.length);
  });

  it("refuses frames shorter than a nonce plus a tag, and a bare tag frame", () => {
    const key = responseKey(vectors.key);
    expect(openResponse(key, nonce, new Uint8Array(27))).toBeNull();
    expect(openResponse(key, nonce, new Uint8Array(28))).toBeNull();
    expect(openResponse(key, nonce, new Uint8Array(0))).toBeNull();
  });

  it("refuses an authentic 28-byte frame whose plaintext is shorter than the status", () => {
    const key = responseKey(vectors.key);
    const sealNonce = hexToBytes(vectors.response.seal_nonce);
    const aad = utf8ToBytes("AQ1 response\n");
    const fullAad = new Uint8Array([...aad, ...nonce]);
    const empty = chacha20poly1305(key, sealNonce, fullAad).encrypt(
      new Uint8Array(0),
    );
    const oneByte = chacha20poly1305(key, sealNonce, fullAad).encrypt(
      new Uint8Array(1),
    );
    const frame = new Uint8Array([...sealNonce, ...empty]);
    expect(frame.length).toBe(28);
    expect(openResponse(key, nonce, frame)).toBeNull();
    expect(
      openResponse(key, nonce, new Uint8Array([...sealNonce, ...oneByte])),
    ).toBeNull();
  });

  it("accepts inputs that are views with a non-zero byte offset", () => {
    const key = responseKey(vectors.key);
    const pad = (bytes: Uint8Array): Uint8Array => {
      const wide = new Uint8Array(bytes.length + 7);
      wide.set(bytes, 3);
      return wide.subarray(3, 3 + bytes.length);
    };
    const body = pad(utf8ToBytes(vectors.body));
    const viewNonce = pad(nonce);
    expect(body.byteOffset).toBe(3);
    expect(
      signRequest(vectors.key, { ...toSign, body, nonce: viewNonce }),
    ).toEqual({
      authorization: vectors.authorization,
      contentDigest: vectors.content_digest,
    });
    const sealed = pad(hexToBytes(vectors.response.sealed));
    const opened = openResponse(key, viewNonce, sealed);
    expect(opened?.status).toBe(200);
    expect(new TextDecoder().decode(opened?.body)).toBe(vectors.response.body);
    const sealedFresh = sealResponse(
      key,
      viewNonce,
      vectors.response.status,
      pad(utf8ToBytes(vectors.response.body)),
      pad(hexToBytes(vectors.response.seal_nonce)),
    );
    expect(bytesToHex(sealedFresh)).toBe(vectors.response.sealed);
    const event = sealEvent(
      key,
      viewNonce,
      vectors.event.seq,
      pad(utf8ToBytes(vectors.event.data)),
      pad(hexToBytes(vectors.event.seal_nonce)),
    );
    expect(event).toBe(vectors.event.sealed_base64);
  });
});

describe("AQ1 random source", () => {
  afterEach(() => {
    vi.unstubAllGlobals();
    setRandomSource();
  });

  it("draws from the platform source by default", () => {
    const first = randomBytes(16);
    expect(first.length).toBe(16);
    expect(randomBytes(16)).not.toEqual(first);
    expect(randomBytes(0).length).toBe(0);
  });

  it("fails loudly when the platform has no secure random source", () => {
    vi.stubGlobal("crypto", undefined);
    expect(() => randomBytes(16)).toThrow(
      "no secure random source; call setRandomSource()",
    );
    vi.stubGlobal("crypto", {});
    expect(() => randomBytes(16)).toThrow(
      "no secure random source; call setRandomSource()",
    );
  });

  it("uses a custom source", () => {
    setRandomSource((length) => new Uint8Array(length).fill(7));
    expect(randomBytes(4)).toEqual(Uint8Array.from([7, 7, 7, 7]));
  });

  it("rejects a source that returns the wrong length", () => {
    setRandomSource(() => new Uint8Array(3));
    expect(() => randomBytes(16)).toThrow(
      "random source returned 3 bytes, expected 16",
    );
  });

  it("restores the default when called without a source", () => {
    setRandomSource(() => new Uint8Array(16));
    expect(randomBytes(16)).toEqual(new Uint8Array(16));
    setRandomSource();
    expect(randomBytes(16)).not.toEqual(new Uint8Array(16));
  });
});
