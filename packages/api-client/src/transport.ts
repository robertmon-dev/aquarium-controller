import { baseUrl, type ApiPath, type DeviceConfig } from "./config";
import { CLOCK_PATH, clockSchema, clocks, type DeviceTime } from "./clock";
import {
  NONCE_LENGTH,
  openResponse,
  randomBytes,
  responseKey,
  signRequest,
  type OpenedResponse,
} from "./signing";

export type FetchImpl = (
  input: string,
  init?: RequestInit,
) => Promise<Response>;

export interface Transport {
  device: DeviceConfig;
  fetchImpl: FetchImpl;
}

export type ApiErrorKind =
  | "unauthorized"
  | "forbidden"
  | "transport"
  | "malformed"
  | "status";

export class ApiError extends Error {
  readonly kind: ApiErrorKind;
  readonly status?: number | undefined;
  readonly detail?: string | undefined;

  public constructor(
    kind: ApiErrorKind,
    message: string,
    status?: number | undefined,
    detail?: string | undefined,
  ) {
    super(message);
    this.name = "ApiError";
    this.kind = kind;
    this.status = status;
    this.detail = detail;
  }
}

export interface SignedResponse {
  response: Response;
  nonce: Uint8Array;
}

const MAX_REASON_LENGTH = 200;
const MAX_TS = 0xffffffff;
const MAX_BODY_BYTES = 16 * 1024;
const SEAL_OVERHEAD_BYTES = 12 + 16 + 2;
const MAX_SEALED_BYTES = MAX_BODY_BYTES + SEAL_OVERHEAD_BYTES;
const encoder = new TextEncoder();
const decoder = new TextDecoder();
const responseKeys = new Map<string, Uint8Array>();

export function deviceResponseKey(token: string): Uint8Array {
  let key = responseKeys.get(token);
  if (!key) {
    key = responseKey(token);
    responseKeys.set(token, key);
  }
  return key;
}

const explain = (status: number, detail: string): string =>
  detail !== "" && detail.length <= MAX_REASON_LENGTH && !detail.startsWith("<")
    ? detail
    : `device returned ${status}`;

const unreachable = (transport: Transport, cause: unknown): ApiError =>
  new ApiError(
    "transport",
    `cannot reach ${transport.device.host}`,
    undefined,
    String(cause),
  );

const rejected = (detail?: string): ApiError =>
  new ApiError("unauthorized", "device rejected the api token", 401, detail);

const refusedInPlain = (method: string): ApiError =>
  method === "GET"
    ? rejected()
    : new ApiError(
        "unauthorized",
        "device refused the signature, or the refusal was forged; the change may have been applied",
        401,
      );

const oversized = (): ApiError =>
  new ApiError("malformed", "device returned an oversized body");

function joined(chunks: Uint8Array[], total: number): Uint8Array {
  const out = new Uint8Array(total);
  let offset = 0;
  for (const chunk of chunks) {
    out.set(chunk, offset);
    offset += chunk.length;
  }
  return out;
}

export async function readLimited(
  response: Response,
  limit: number,
): Promise<Uint8Array> {
  if (!response.body) {
    const bytes = new Uint8Array(await response.arrayBuffer());
    if (bytes.length > limit) throw oversized();
    return bytes;
  }
  const reader = response.body.getReader();
  const chunks: Uint8Array[] = [];
  let total = 0;
  for (;;) {
    const { done, value } = await reader.read();
    if (done) return joined(chunks, total);
    total += value.length;
    if (total > limit) {
      await reader.cancel().catch(() => undefined);
      throw oversized();
    }
    chunks.push(value);
  }
}

async function readBody(
  transport: Transport,
  response: Response,
  limit: number,
): Promise<Uint8Array> {
  try {
    return await readLimited(response, limit);
  } catch (cause) {
    if (cause instanceof ApiError) throw cause;
    throw unreachable(transport, cause);
  }
}

function signable(origin: string, time: DeviceTime): DeviceTime {
  if (time.ts > MAX_TS) {
    clocks.forget(origin);
    throw new ApiError("malformed", "device clock is out of range");
  }
  return time;
}

async function deviceTime(
  transport: Transport,
  refresh: boolean,
): Promise<DeviceTime> {
  const origin = baseUrl(transport.device);
  const known = refresh ? null : clocks.read(origin);
  if (known) return signable(origin, known);

  let response: Response;
  try {
    response = await transport.fetchImpl(`${origin}${CLOCK_PATH}`);
  } catch (cause) {
    throw unreachable(transport, cause);
  }
  if (!response.ok) {
    throw new ApiError(
      "status",
      `device clock returned ${response.status}`,
      response.status,
    );
  }

  const text = decoder.decode(
    await readBody(transport, response, MAX_BODY_BYTES),
  );
  let clock: unknown;
  try {
    clock = JSON.parse(text);
  } catch (cause) {
    throw new ApiError(
      "malformed",
      "device clock is not json",
      undefined,
      String(cause),
    );
  }
  const parsed = clockSchema.safeParse(clock);
  if (!parsed.success) {
    throw new ApiError(
      "malformed",
      "device clock is malformed",
      undefined,
      parsed.error.message,
    );
  }
  return signable(origin, clocks.learn(origin, parsed.data));
}

export function refusal(status: number, text: string): ApiError {
  const detail = text.trim();
  if (status === 401) return rejected(detail);
  if (status === 403) {
    return new ApiError("forbidden", "this token may only read", 403);
  }
  return new ApiError("status", explain(status, detail), status, detail);
}

export async function openSealed(
  transport: Transport,
  response: Response,
  nonce: Uint8Array,
): Promise<OpenedResponse | null> {
  return openResponse(
    deviceResponseKey(transport.device.token),
    nonce,
    await readBody(transport, response, MAX_SEALED_BYTES),
  );
}

export interface SignedHeaders {
  headers: { authorization: string; "content-digest": string };
  nonce: Uint8Array;
}

export async function signedHeaders(
  transport: Transport,
  method: string,
  target: string,
  body: string,
  refresh: boolean,
): Promise<SignedHeaders> {
  const time = await deviceTime(transport, refresh);
  const nonce = randomBytes(NONCE_LENGTH);
  const signature = signRequest(transport.device.token, {
    method: method.toUpperCase(),
    target,
    boot: time.boot,
    ts: time.ts,
    nonce,
    body: encoder.encode(body),
  });
  return {
    headers: {
      authorization: signature.authorization,
      "content-digest": signature.contentDigest,
    },
    nonce,
  };
}

export async function signedFetch(
  transport: Transport,
  path: string,
  init: RequestInit = {},
): Promise<SignedResponse> {
  const url = `${baseUrl(transport.device)}${path}`;
  const { pathname, search } = new URL(url);
  const method = (init.method ?? "GET").toUpperCase();
  if (init.body != null && typeof init.body !== "string") {
    throw new TypeError("a signed request body must be a string");
  }
  const body = init.body ?? "";

  for (let refresh = false; ; refresh = true) {
    const { headers: signature, nonce } = await signedHeaders(
      transport,
      method,
      `${pathname}${search}`,
      body,
      refresh,
    );

    const headers = new Headers(init.headers);
    if (init.body != null && !headers.has("content-type")) {
      headers.set("content-type", "application/json");
    }
    headers.set("authorization", signature.authorization);
    headers.set("content-digest", signature["content-digest"]);

    let response: Response;
    try {
      response = await transport.fetchImpl(url, { ...init, method, headers });
    } catch (cause) {
      throw unreachable(transport, cause);
    }

    if (response.status !== 401) return { response, nonce };
    const opened = await openSealed(transport, response, nonce);
    if (!opened) throw refusedInPlain(method);
    const reason = decoder.decode(opened.body).trim();
    if (opened.status !== 401 || reason !== "stale" || refresh) {
      throw rejected(reason);
    }
  }
}

export const request = async <T>(
  transport: Transport,
  path: ApiPath,
  init: RequestInit = {},
): Promise<T> => {
  const { response, nonce } = await signedFetch(transport, path, init);
  const opened = await openSealed(transport, response, nonce);
  if (!opened) {
    throw new ApiError(
      "malformed",
      "device returned a body that does not decrypt",
    );
  }

  const { status } = opened;
  const text = decoder.decode(opened.body);

  if (status < 200 || status >= 300) throw refusal(status, text);
  if (status === 204 || status === 202) {
    return undefined as T;
  }
  try {
    return JSON.parse(text) as T;
  } catch (cause) {
    throw new ApiError(
      "malformed",
      "device returned a body that is not json",
      status,
      String(cause),
    );
  }
};
