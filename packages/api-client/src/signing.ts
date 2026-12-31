import { chacha20poly1305 } from "@noble/ciphers/chacha.js";
import { hkdf } from "@noble/hashes/hkdf.js";
import { hmac } from "@noble/hashes/hmac.js";
import { sha256 } from "@noble/hashes/sha2.js";
import { bytesToHex, hexToBytes, utf8ToBytes } from "@noble/hashes/utils.js";

export const SCHEME = "AQ1";
export const NONCE_LENGTH = 16;
const BOOT_HEX = /^[0-9a-f]{16}$/;
const NONCE_HEX = /^[0-9a-f]{32}$/;
const SIG_HEX = /^[0-9a-f]{64}$/;
const DECIMAL = /^[0-9]+$/;
const MAX_TS = 0xffffffff;
const KEY_LENGTH = 32;
const MAX_STATUS = 0xffff;
const SEAL_NONCE_LENGTH = 12;
const TAG_LENGTH = 16;
const RESPONSE_INFO = utf8ToBytes("AQ1 response");
const RESPONSE_PREFIX = utf8ToBytes("AQ1 response\n");
const EVENT_PREFIX = utf8ToBytes("AQ1 event\n");

export type RandomBytes = (length: number) => Uint8Array;

const defaultRandomSource: RandomBytes = (length) => {
  const getRandomValues = globalThis.crypto?.getRandomValues?.bind(
    globalThis.crypto,
  );
  if (!getRandomValues) {
    throw new Error("no secure random source; call setRandomSource()");
  }
  return getRandomValues(new Uint8Array(length));
};

let randomSource: RandomBytes = defaultRandomSource;

export function setRandomSource(source?: RandomBytes): void {
  randomSource = source ?? defaultRandomSource;
}

export function randomBytes(length: number): Uint8Array {
  const bytes = randomSource(length);
  if (bytes.length !== length) {
    throw new Error(
      `random source returned ${bytes.length} bytes, expected ${length}`,
    );
  }
  return bytes;
}

export interface RequestToSign {
  method: string;
  target: string;
  boot: string;
  ts: number;
  nonce: Uint8Array;
  body: Uint8Array;
}

export interface SignatureHeaders {
  authorization: string;
  contentDigest: string;
}

export interface Authorization {
  boot: string;
  ts: number;
  nonce: Uint8Array;
  sig: string;
}

export interface OpenedResponse {
  status: number;
  body: Uint8Array;
}

export function canonical(
  request: Omit<RequestToSign, "body"> & { digest: string },
): string {
  return [
    SCHEME,
    request.method,
    request.target,
    request.boot,
    String(request.ts),
    bytesToHex(request.nonce),
    request.digest,
  ].join("\n");
}

function isU32(value: number): boolean {
  return Number.isInteger(value) && value >= 0 && value <= MAX_TS;
}

function requireKey(key: string): void {
  if (key.length === 0) throw new Error("key must not be empty");
}

export function signRequest(
  key: string,
  request: RequestToSign,
): SignatureHeaders {
  requireKey(key);
  if (!isU32(request.ts))
    throw new RangeError("ts must be an integer in 0..4294967295");
  if (request.nonce.length !== NONCE_LENGTH) {
    throw new RangeError(`nonce must be ${NONCE_LENGTH} bytes`);
  }
  if (!BOOT_HEX.test(request.boot)) {
    throw new RangeError("boot must be 16 lowercase hex characters");
  }
  const digest = bytesToHex(sha256(request.body));
  const text = canonical({ ...request, digest });
  const sig = bytesToHex(hmac(sha256, utf8ToBytes(key), utf8ToBytes(text)));
  return {
    authorization: `${SCHEME} boot=${request.boot}, ts=${request.ts}, nonce=${bytesToHex(request.nonce)}, sig=${sig}`,
    contentDigest: `sha-256=${digest}`,
  };
}

export function parseAuthorization(
  header: string | null | undefined,
): Authorization | null {
  if (!header?.startsWith(`${SCHEME} `)) return null;
  const fields = new Map<string, string>();
  for (const raw of header.slice(SCHEME.length + 1).split(",")) {
    const pair = raw.trim();
    const separator = pair.indexOf("=");
    if (separator < 0) return null;
    const name = pair.slice(0, separator);
    if (name !== "boot" && name !== "ts" && name !== "nonce" && name !== "sig")
      return null;
    if (fields.has(name)) return null;
    fields.set(name, pair.slice(separator + 1));
  }
  const boot = fields.get("boot");
  const nonce = fields.get("nonce");
  const sig = fields.get("sig");
  const tsText = fields.get("ts");
  if (
    boot === undefined ||
    nonce === undefined ||
    sig === undefined ||
    tsText === undefined ||
    !BOOT_HEX.test(boot) ||
    !NONCE_HEX.test(nonce) ||
    !SIG_HEX.test(sig) ||
    !DECIMAL.test(tsText)
  ) {
    return null;
  }
  const ts = Number(tsText);
  if (ts > MAX_TS) return null;
  return { boot, ts, nonce: hexToBytes(nonce), sig };
}

export function responseKey(key: string): Uint8Array {
  requireKey(key);
  return hkdf(sha256, utf8ToBytes(key), undefined, RESPONSE_INFO, 32);
}

function concat(...parts: Uint8Array[]): Uint8Array {
  const out = new Uint8Array(
    parts.reduce((total, part) => total + part.length, 0),
  );
  let offset = 0;
  for (const part of parts) {
    out.set(part, offset);
    offset += part.length;
  }
  return out;
}

function eventAad(nonce: Uint8Array, seq: number): Uint8Array {
  if (!isU32(seq))
    throw new RangeError("seq must be an integer in 0..4294967295");
  const counter = new Uint8Array(4);
  new DataView(counter.buffer).setUint32(0, seq);
  return concat(EVENT_PREFIX, nonce, counter);
}

function toBase64(bytes: Uint8Array): string {
  let binary = "";
  for (const byte of bytes) binary += String.fromCharCode(byte);
  return btoa(binary);
}

function seal(
  key: Uint8Array,
  aad: Uint8Array,
  plaintext: Uint8Array,
  sealNonce: Uint8Array,
): Uint8Array {
  return concat(
    sealNonce,
    chacha20poly1305(key, sealNonce, aad).encrypt(plaintext),
  );
}

function open(
  key: Uint8Array,
  aad: Uint8Array,
  sealed: Uint8Array,
): Uint8Array | null {
  if (key.length !== KEY_LENGTH)
    throw new RangeError(`key must be ${KEY_LENGTH} bytes`);
  if (sealed.length < SEAL_NONCE_LENGTH + TAG_LENGTH) return null;
  const cipher = chacha20poly1305(
    key,
    sealed.subarray(0, SEAL_NONCE_LENGTH),
    aad,
  );
  try {
    return cipher.decrypt(sealed.subarray(SEAL_NONCE_LENGTH));
  } catch {
    return null;
  }
}

export function sealResponse(
  key: Uint8Array,
  nonce: Uint8Array,
  status: number,
  body: Uint8Array,
  sealNonce: Uint8Array,
): Uint8Array {
  if (!Number.isInteger(status) || status < 0 || status > MAX_STATUS) {
    throw new RangeError("status must be an integer in 0..65535");
  }
  const plain = new Uint8Array(2 + body.length);
  new DataView(plain.buffer).setUint16(0, status);
  plain.set(body, 2);
  return seal(key, concat(RESPONSE_PREFIX, nonce), plain, sealNonce);
}

export function openResponse(
  key: Uint8Array,
  nonce: Uint8Array,
  sealed: Uint8Array,
): OpenedResponse | null {
  const plain = open(key, concat(RESPONSE_PREFIX, nonce), sealed);
  if (!plain || plain.length < 2) return null;
  const status = new DataView(
    plain.buffer,
    plain.byteOffset,
    plain.byteLength,
  ).getUint16(0);
  return { status, body: plain.slice(2) };
}

export function sealEvent(
  key: Uint8Array,
  nonce: Uint8Array,
  seq: number,
  plaintext: Uint8Array,
  sealNonce: Uint8Array,
): string {
  return toBase64(seal(key, eventAad(nonce, seq), plaintext, sealNonce));
}

export function openEvent(
  key: Uint8Array,
  nonce: Uint8Array,
  seq: number,
  data: string,
): Uint8Array | null {
  if (!isU32(seq)) return null;
  let sealed: Uint8Array;
  try {
    sealed = Uint8Array.from(atob(data), (char) => char.charCodeAt(0));
  } catch {
    return null;
  }
  return open(key, eventAad(nonce, seq), sealed);
}
