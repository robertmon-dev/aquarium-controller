import { EVENTS_PATH } from "./config";
import type { TankTelemetryDto } from "./generated";
import { openEvent } from "./signing";
import {
  ApiError,
  deviceResponseKey,
  openSealed,
  refusal,
  signedFetch,
  type SignedResponse,
  type Transport,
} from "./transport";

export interface StreamOptions {
  staleAfterMs?: number;
}

const STALE_AFTER_MS = 15_000;
const MAX_FRAME_CHARS = 32 * 1024;
const textDecoder = new TextDecoder();

export type SseEvent = {
  event: string;
  data: string;
};

export class SseDecoder {
  private buffer = "";

  push(chunk: string): SseEvent[] {
    this.buffer += chunk.replace(/\r\n/g, "\n").replace(/\r/g, "\n");

    const events: SseEvent[] = [];
    let boundary = this.buffer.indexOf("\n\n");

    while (boundary !== -1) {
      const frame = this.buffer.slice(0, boundary);
      this.buffer = this.buffer.slice(boundary + 2);

      const event = decodeFrame(frame);
      if (event) events.push(event);

      boundary = this.buffer.indexOf("\n\n");
    }

    if (this.buffer.length > MAX_FRAME_CHARS) {
      throw new ApiError("malformed", "event stream frame is too large");
    }
    return events;
  }
}

function decodeFrame(frame: string): SseEvent | null {
  let name: string | null = null;
  const data: string[] = [];

  for (const line of frame.split("\n")) {
    if (line === "" || line.startsWith(":")) continue;

    const colon = line.indexOf(":");
    const field = colon === -1 ? line : line.slice(0, colon);
    const rawValue = colon === -1 ? "" : line.slice(colon + 1);
    const value = rawValue.startsWith(" ") ? rawValue.slice(1) : rawValue;

    if (field === "event") name = value;
    else if (field === "data") data.push(value);
  }

  if (data.length === 0) return null;

  return { event: name ?? "message", data: data.join("\n") };
}

const isEventStream = (response: Response): boolean =>
  response.ok &&
  (response.headers.get("content-type") ?? "").startsWith("text/event-stream");

async function refused(
  transport: Transport,
  response: Response,
  nonce: Uint8Array,
): Promise<ApiError> {
  const opened = await openSealed(transport, response, nonce);
  if (!opened) {
    return new ApiError(
      "malformed",
      "device returned a body that does not decrypt",
      response.status,
    );
  }
  if (opened.status >= 200 && opened.status < 300) {
    return new ApiError(
      "malformed",
      "device did not answer with an event stream",
      opened.status,
    );
  }
  return refusal(opened.status, textDecoder.decode(opened.body));
}

export async function* streamTelemetry(
  transport: Transport,
  signal?: AbortSignal,
  options: StreamOptions = {},
): AsyncGenerator<TankTelemetryDto> {
  const aborted = (cause: unknown): unknown =>
    signal?.aborted ? signal.reason : cause;

  let signed: SignedResponse;
  try {
    signed = await signedFetch(transport, EVENTS_PATH, {
      headers: { accept: "text/event-stream" },
      ...(signal ? { signal } : {}),
    });
  } catch (cause) {
    throw aborted(cause);
  }
  const { response, nonce } = signed;

  if (!isEventStream(response)) {
    throw await refused(transport, response, nonce);
  }
  if (!response.body) {
    throw new ApiError(
      "malformed",
      "event stream response had no body",
      response.status,
    );
  }

  const key = deviceResponseKey(transport.device.token);
  const staleAfterMs = options.staleAfterMs ?? STALE_AFTER_MS;
  const reader = response.body.getReader();
  const utf8 = new TextDecoder();
  const sse = new SseDecoder();
  let seq = 0;
  let stale = false;
  let deadline: ReturnType<typeof setTimeout> | undefined;

  const watch = () => {
    clearTimeout(deadline);
    deadline = setTimeout(() => {
      stale = true;
      void reader.cancel().catch(() => undefined);
    }, staleAfterMs);
  };

  try {
    watch();
    for (;;) {
      let chunk: ReadableStreamReadResult<Uint8Array>;
      try {
        chunk = await reader.read();
      } catch (cause) {
        throw aborted(
          new ApiError(
            "transport",
            `lost the event stream from ${transport.device.host}`,
            undefined,
            String(cause),
          ),
        );
      }
      if (signal?.aborted) throw signal.reason;
      if (stale) {
        throw new ApiError(
          "transport",
          `no telemetry from ${transport.device.host} in ${staleAfterMs} ms`,
        );
      }
      if (chunk.done) return;

      const text = utf8.decode(chunk.value, { stream: true });
      for (const event of sse.push(text)) {
        const plain = openEvent(key, nonce, seq, event.data);
        if (!plain) {
          throw new ApiError(
            "malformed",
            "telemetry event did not decrypt",
            response.status,
          );
        }
        if (event.event !== "telemetry") {
          throw new ApiError(
            "malformed",
            "unexpected event in the telemetry stream",
            response.status,
          );
        }
        seq += 1;
        watch();

        const snapshot = tryParse(textDecoder.decode(plain));
        if (snapshot) yield snapshot;
      }
    }
  } finally {
    clearTimeout(deadline);
    void reader.cancel().catch(() => undefined);
  }
}

function tryParse(data: string): TankTelemetryDto | null {
  try {
    return JSON.parse(data) as TankTelemetryDto;
  } catch {
    return null;
  }
}
