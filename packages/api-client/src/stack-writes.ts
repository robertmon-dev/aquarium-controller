import { clockSchema, clocks, type DeviceTime } from "./clock";
import { NONCE_LENGTH, randomBytes, signRequest } from "./signing";
import { readLimited } from "./transport";

export const STACK_CLOCK_PATH = "/iron-vox/auth/clock";

export class MissingIronVoxTokenError extends Error {
  constructor() {
    super("Iron Vox token is not set");
    this.name = "MissingIronVoxTokenError";
  }
}

const MAX_CLOCK_BYTES = 4 * 1024;
const encoder = new TextEncoder();
const decoder = new TextDecoder();

async function readClock(response: Response): Promise<unknown> {
  let text: string;
  try {
    text = decoder.decode(await readLimited(response, MAX_CLOCK_BYTES));
  } catch {
    throw new Error("Iron Vox clock answer is unreadable");
  }
  try {
    return JSON.parse(text);
  } catch {
    throw new Error("Iron Vox clock is not JSON");
  }
}

async function stackTime(base: string, refresh: boolean): Promise<DeviceTime> {
  const url = `${base}${STACK_CLOCK_PATH}`;
  const known = refresh ? null : clocks.read(url);
  if (known) return known;
  const response = await fetch(url, { cache: "no-store", redirect: "error" });
  if (!response.ok) {
    throw new Error(`Iron Vox clock returned HTTP ${response.status}`);
  }
  const clock = clockSchema.safeParse(await readClock(response));
  if (!clock.success) throw new Error("Iron Vox clock is malformed");
  return clocks.learn(url, clock.data);
}

async function attempt(
  base: string,
  token: string,
  method: string,
  path: string,
  body: string | undefined,
  refresh: boolean,
): Promise<Response> {
  const url = `${base}${path}`;
  const { pathname, search } = new URL(url, "http://localhost");
  const time = await stackTime(base, refresh);
  const signature = signRequest(token, {
    method,
    target: `${pathname}${search}`,
    boot: time.boot,
    ts: time.ts,
    nonce: randomBytes(NONCE_LENGTH),
    body: encoder.encode(body ?? ""),
  });
  return fetch(url, {
    method,
    redirect: "error",
    headers: {
      ...(body === undefined ? {} : { "content-type": "application/json" }),
      authorization: signature.authorization,
      "content-digest": signature.contentDigest,
    },
    ...(body === undefined ? {} : { body }),
  });
}

export async function signedStackWrite(
  base: string,
  token: string | undefined,
  method: string,
  path: string,
  body?: string,
): Promise<Response> {
  if (!token) throw new MissingIronVoxTokenError();
  const verb = method.toUpperCase();
  const first = await attempt(base, token, verb, path, body, false);
  if (first.status !== 401) return first;
  const reason = (await first.clone().text().catch(() => "")).trim();
  if (reason !== "stale") return first;
  return attempt(base, token, verb, path, body, true);
}
