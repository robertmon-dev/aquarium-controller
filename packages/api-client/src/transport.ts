import { z } from "zod";
import { baseUrl, type ApiPath, type DeviceConfig } from "./config";
import { CLOCK_PATH, clocks, type DeviceTime } from "./clock";
import {
  NONCE_LENGTH,
  openResponse,
  randomBytes,
  responseKey,
  signRequest,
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
const encoder = new TextEncoder();

const clockGuard = z.object({
  boot: z.string().regex(/^[0-9a-f]{16}$/),
  now: z.number().int().nonnegative(),
});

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

async function deviceTime(
  transport: Transport,
  refresh: boolean,
): Promise<DeviceTime> {
  const origin = baseUrl(transport.device);
  const known = refresh ? null : clocks.read(origin);
  if (known) return known;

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

  let clock: unknown;
  try {
    clock = await response.json();
  } catch (cause) {
    throw new ApiError(
      "malformed",
      "device clock is not json",
      response.status,
      String(cause),
    );
  }
  const parsed = clockGuard.safeParse(clock);
  if (!parsed.success) {
    throw new ApiError(
      "malformed",
      "device clock is malformed",
      response.status,
      parsed.error.message,
    );
  }
  return clocks.learn(origin, parsed.data);
}

export async function signedFetch(
  transport: Transport,
  path: string,
  init: RequestInit = {},
): Promise<SignedResponse> {
  const url = `${baseUrl(transport.device)}${path}`;
  const method = (init.method ?? "GET").toUpperCase();
  if (init.body != null && typeof init.body !== "string") {
    throw new TypeError("a signed request body must be a string");
  }
  const body = encoder.encode(init.body ?? "");

  for (const refresh of [false, true]) {
    const time = await deviceTime(transport, refresh);
    const { pathname, search } = new URL(url);
    const nonce = randomBytes(NONCE_LENGTH);
    const signature = signRequest(transport.device.token, {
      method,
      target: `${pathname}${search}`,
      boot: time.boot,
      ts: time.ts,
      nonce,
      body,
    });

    let response: Response;
    try {
      response = await transport.fetchImpl(url, {
        ...init,
        method,
        headers: {
          authorization: signature.authorization,
          "content-digest": signature.contentDigest,
          ...(init.body === undefined
            ? {}
            : { "content-type": "application/json" }),
          ...init.headers,
        },
      });
    } catch (cause) {
      throw unreachable(transport, cause);
    }

    if (response.status !== 401) return { response, nonce };
    const reason = (await response.text().catch(() => "")).trim();
    if (reason !== "stale") break;
  }
  throw new ApiError("unauthorized", "device rejected the api token", 401);
}

export const request = async <T>(
  transport: Transport,
  path: ApiPath,
  init: RequestInit = {},
): Promise<T> => {
  const { response, nonce } = await signedFetch(transport, path, init);
  const sealed = new Uint8Array(
    await response.arrayBuffer().catch(() => new ArrayBuffer(0)),
  );
  const opened = openResponse(
    responseKey(transport.device.token),
    nonce,
    sealed,
  );
  if (!opened) {
    throw new ApiError(
      "malformed",
      "device returned a body that does not decrypt",
      response.status,
    );
  }

  const { status } = opened;
  const text = new TextDecoder().decode(opened.body);

  if (status === 403) {
    throw new ApiError("forbidden", "this token may only read", 403);
  }
  if (status === 204 || status === 202) {
    return undefined as T;
  }
  if (status < 200 || status >= 300) {
    const detail = text.trim();
    throw new ApiError("status", explain(status, detail), status, detail);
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
