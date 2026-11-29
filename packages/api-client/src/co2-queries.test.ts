import { QueryClient } from "@tanstack/react-query";
import { describe, expect, it } from "vitest";
import { cacheCo2Status } from "./co2-queries";
import type { Co2StatusDto } from "./generated";
import { queryKeys } from "./query-keys";

const device = { host: "10.0.0.2", port: 80, token: "tok" };

const closed: Co2StatusDto = {
  open: false,
  reason: "outside_window",
  mode: "auto",
  override_expires_in_s: null,
  manual_lock: false,
  ph_latch: null,
  lockout_unsaved: false,
  window: { opens_at_min: 330, closes_at_min: 915 },
  fault: null,
};

const held: Co2StatusDto = {
  ...closed,
  open: true,
  reason: null,
  mode: "manual_on",
  override_expires_in_s: 3600,
};

describe("cacheCo2Status", () => {
  it("stores the status a command returned", async () => {
    const client = new QueryClient();

    await cacheCo2Status(client, device, held);

    expect(client.getQueryData(queryKeys.co2(device))).toEqual(held);
  });

  it("does not let a read that started earlier overwrite it", async () => {
    const client = new QueryClient({
      defaultOptions: { queries: { retry: false } },
    });
    let answer: (status: Co2StatusDto) => void = () => undefined;

    const read = client
      .fetchQuery({
        queryKey: queryKeys.co2(device),
        queryFn: () =>
          new Promise<Co2StatusDto>((resolve) => {
            answer = resolve;
          }),
      })
      .catch(() => undefined);

    await cacheCo2Status(client, device, held);
    answer(closed);
    await read;

    expect(client.getQueryData(queryKeys.co2(device))).toEqual(held);
  });
});
