import { describe, expect, it } from "vitest";
import { baseUrl, endpointUrl, eventsUrl } from "./config";

const device = { host: "192.168.1.50", port: 80, token: "s3cret" };

describe("baseUrl", () => {
  it("builds an http origin from host and port", () => {
    expect(baseUrl(device)).toBe("http://192.168.1.50:80");
  });
});

describe("endpointUrl", () => {
  it("joins the origin with an api path", () => {
    expect(endpointUrl(device, "/api/telemetry")).toBe(
      "http://192.168.1.50:80/api/telemetry",
    );
  });
});

describe("eventsUrl", () => {
  it("points at the events path without the token", () => {
    expect(eventsUrl(device)).toBe("http://192.168.1.50:80/api/events");
  });
});
