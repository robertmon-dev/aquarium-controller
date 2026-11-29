import { baseUrl, type DeviceConfig } from "@aquarium/api-client";

export type SubmitMethod = "get" | "put" | "post" | "delete" | "patch";

export interface SwaggerRequest {
  headers?: Record<string, string>;
  [key: string]: unknown;
}

export interface SwaggerConfig {
  spec: Record<string, unknown>;
  requestInterceptor: (request: SwaggerRequest) => SwaggerRequest;
  supportedSubmitMethods: SubmitMethod[];
}

const ALL_METHODS: SubmitMethod[] = ["get", "put", "post", "delete", "patch"];

export function swaggerConfig(
  spec: Record<string, unknown>,
  device: DeviceConfig | null,
): SwaggerConfig {
  if (!device) {
    return {
      spec,
      requestInterceptor: (request) => request,
      supportedSubmitMethods: [],
    };
  }

  return {
    spec: { ...spec, servers: [{ url: baseUrl(device) }] },
    requestInterceptor: (request) => {
      request.headers = {
        ...request.headers,
        Authorization: `Bearer ${device.token}`,
      };
      return request;
    },
    supportedSubmitMethods: ALL_METHODS,
  };
}
