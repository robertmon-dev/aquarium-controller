import { describe, expect, it } from "vitest";
import { swaggerConfig } from "./swagger-config";

const spec = {
  openapi: "3.1.0",
  servers: [{ url: "http://{device}" }],
  paths: {},
};

const device = { host: "10.0.0.2", port: 8080, token: "tok" };

describe("swaggerConfig", () => {
  it("points the spec at the configured device without touching the original", () => {
    const config = swaggerConfig(spec, device);

    expect(config.spec.servers).toEqual([{ url: "http://10.0.0.2:8080" }]);
    expect(spec.servers).toEqual([{ url: "http://{device}" }]);
  });

  it("adds the bearer token to every request", () => {
    const config = swaggerConfig(spec, device);

    const request = config.requestInterceptor({
      url: "http://10.0.0.2:8080/api/co2",
      headers: { accept: "application/json" },
    });

    expect(request.headers).toEqual({
      accept: "application/json",
      Authorization: "Bearer tok",
    });
  });

  it("adds the bearer token to a request without headers", () => {
    const config = swaggerConfig(spec, device);

    expect(config.requestInterceptor({ url: "/api/co2" }).headers).toEqual({
      Authorization: "Bearer tok",
    });
  });

  it("lets every method run against a configured device", () => {
    expect(swaggerConfig(spec, device).supportedSubmitMethods).toEqual([
      "get",
      "put",
      "post",
      "delete",
      "patch",
    ]);
  });

  it("disables requests without a device and leaves them untouched", () => {
    const config = swaggerConfig(spec, null);

    expect(config.supportedSubmitMethods).toEqual([]);
    expect(config.spec).toBe(spec);
    expect(config.requestInterceptor({ headers: {} }).headers).toEqual({});
  });
});
