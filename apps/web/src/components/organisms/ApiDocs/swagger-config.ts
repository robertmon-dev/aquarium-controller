import {
  baseUrl,
  CLOCK_PATH,
  deviceResponseKey,
  openResponse,
  signedHeaders,
  type Transport,
} from "@aquarium/api-client";

export type SubmitMethod = "get" | "put" | "post" | "delete" | "patch";

export interface SwaggerRequest {
  url: string;
  method?: string;
  body?: unknown;
  headers?: Record<string, string>;
  [key: string]: unknown;
}

export interface SwaggerResponse {
  url: string;
  status: number;
  ok?: boolean;
  statusText?: string;
  headers?: Record<string, string | string[]>;
  data?: unknown;
  text?: unknown;
  body?: unknown;
  obj?: unknown;
  [key: string]: unknown;
}

export interface SwaggerConfig {
  spec: Record<string, unknown>;
  requestInterceptor: (
    request: SwaggerRequest,
  ) => Promise<SwaggerRequest> | SwaggerRequest;
  responseInterceptor: (
    response: SwaggerResponse,
  ) => Promise<SwaggerResponse> | SwaggerResponse;
  supportedSubmitMethods: SubmitMethod[];
}

const ALL_METHODS: SubmitMethod[] = ["get", "put", "post", "delete", "patch"];
const MAX_PENDING_PER_URL = 32;
const MAX_PENDING_URLS = 256;
const JSON_TYPE = "application/json";
const TEXT_TYPE = "text/plain; charset=utf-8";
const UNREADABLE = "the device answer does not decrypt";
const decoder = new TextDecoder();

const parseUrl = (url: string): URL | null => {
  try {
    return new URL(url);
  } catch {
    return null;
  }
};

const parseJson = (text: string): { value: unknown } | null => {
  if (text.trim() === "") return null;
  try {
    return { value: JSON.parse(text) };
  } catch {
    return null;
  }
};

async function bytesOf(data: unknown): Promise<Uint8Array | null> {
  if (ArrayBuffer.isView(data)) {
    return new Uint8Array(data.buffer, data.byteOffset, data.byteLength);
  }
  if (data instanceof ArrayBuffer) return new Uint8Array(data);
  if (
    typeof data === "object" &&
    data !== null &&
    "arrayBuffer" in data &&
    typeof data.arrayBuffer === "function"
  ) {
    return new Uint8Array((await data.arrayBuffer()) as ArrayBuffer);
  }
  return null;
}

const withoutContentType = (
  headers: SwaggerResponse["headers"],
): Record<string, string | string[]> =>
  Object.fromEntries(
    Object.entries(headers ?? {}).filter(
      ([name]) => name.toLowerCase() !== "content-type",
    ),
  );

const PARSED_FIELDS = ["body", "obj", "parseError"];

const withoutParsed = (response: SwaggerResponse): SwaggerResponse =>
  Object.fromEntries(
    Object.entries(response).filter(([name]) => !PARSED_FIELDS.includes(name)),
  ) as SwaggerResponse;

function unreadable(response: SwaggerResponse): SwaggerResponse {
  const rest = withoutParsed(response);
  return {
    ...rest,
    ok: false,
    statusText: `${UNREADABLE} (status ${response.status})`,
    headers: {
      ...withoutContentType(response.headers),
      "content-type": TEXT_TYPE,
    },
    text: "",
    data: "",
  };
}

function presented(
  response: SwaggerResponse,
  status: number,
  text: string,
): SwaggerResponse {
  const rest = withoutParsed(response);
  const parsed = parseJson(text);
  return {
    ...rest,
    status,
    ok: status >= 200 && status < 300,
    statusText: "",
    headers: {
      ...withoutContentType(response.headers),
      "content-type": parsed ? JSON_TYPE : TEXT_TYPE,
    },
    text,
    data: text,
    ...(parsed ? { body: parsed.value, obj: parsed.value } : {}),
  };
}

export function swaggerConfig(
  spec: Record<string, unknown>,
  transport: Transport | null,
): SwaggerConfig {
  if (!transport) {
    return {
      spec,
      requestInterceptor: (request) => request,
      responseInterceptor: (response) => response,
      supportedSubmitMethods: [],
    };
  }

  const origin = baseUrl(transport.device);
  const deviceOrigin = new URL(origin).origin;
  const pending = new Map<string, Uint8Array[]>();

  const remember = (href: string, nonce: Uint8Array) => {
    const waiting = pending.get(href) ?? [];
    waiting.push(nonce);
    pending.delete(href);
    pending.set(href, waiting.slice(-MAX_PENDING_PER_URL));
    if (pending.size > MAX_PENDING_URLS) {
      const oldest = pending.keys().next();
      if (!oldest.done) pending.delete(oldest.value);
    }
  };

  return {
    spec: { ...spec, servers: [{ url: origin }] },
    requestInterceptor: async (request) => {
      const url = parseUrl(request.url);
      if (!url || url.origin !== deviceOrigin) return request;
      const refusingRedirects = { ...request, redirect: "error" };
      if (url.pathname === CLOCK_PATH) return refusingRedirects;
      if (request.body != null && typeof request.body !== "string") {
        throw new TypeError("a signed request body must be a string");
      }

      const { headers, nonce } = await signedHeaders(
        transport,
        request.method ?? "GET",
        `${url.pathname}${url.search}`,
        request.body ?? "",
        true,
      );

      remember(url.href, nonce);
      return {
        ...refusingRedirects,
        headers: { ...request.headers, ...headers },
      };
    },
    responseInterceptor: async (response) => {
      const url = parseUrl(response.url);
      if (url && url.origin !== deviceOrigin) return response;
      if (url?.pathname === CLOCK_PATH) return response;

      const sealed = await bytesOf(response.data);
      if (!url || !sealed) return unreadable(response);

      const waiting = pending.get(url.href) ?? [];
      const key = deviceResponseKey(transport.device.token);
      for (let index = waiting.length - 1; index >= 0; index--) {
        const opened = openResponse(key, waiting[index]!, sealed);
        if (!opened) continue;
        waiting.splice(index, 1);
        if (waiting.length === 0) pending.delete(url.href);
        return presented(response, opened.status, decoder.decode(opened.body));
      }
      return unreadable(response);
    },
    supportedSubmitMethods: ALL_METHODS,
  };
}
