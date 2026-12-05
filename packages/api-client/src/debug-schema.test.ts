import { describe, expect, it } from "vitest";
import { assertDebugState } from "./debug-schema";

const valid = {
  interlocks: {
    enabled: true,
    blocked: [{ group: "pumps", id: "return", reason: "sump_low" }],
  },
  outputs: [
    {
      group: "pumps",
      id: "return",
      on: false,
      duty_percent: null,
      remaining_s: null,
      fault: null,
    },
    {
      group: "rgbw",
      id: "red",
      on: true,
      duty_percent: 40,
      remaining_s: 512,
      fault: null,
    },
  ],
};

describe("assertDebugState", () => {
  it("accepts a well-formed state", () => {
    expect(assertDebugState(valid)).toEqual(valid);
  });

  it("names the field that is wrong", () => {
    expect(() =>
      assertDebugState({
        ...valid,
        interlocks: { enabled: true, blocked: [{ group: "pumps", id: "uv", reason: "nope" }] },
      }),
    ).toThrow(/interlocks\.blocked\.0\.reason/);
  });

  it("rejects an unknown group", () => {
    expect(() =>
      assertDebugState({
        ...valid,
        outputs: [{ ...valid.outputs[0], group: "fans" }],
      }),
    ).toThrow(/outputs\.0\.group/);
  });

  it("accepts the CO2 valve and its pH blockers", () => {
    const co2 = {
      interlocks: {
        enabled: true,
        blocked: [
          { group: "co2", id: "valve", reason: "ph_low" },
          { group: "co2", id: "valve", reason: "ph_unavailable" },
        ],
      },
      outputs: [
        {
          group: "co2",
          id: "valve",
          on: false,
          duty_percent: null,
          remaining_s: null,
          fault: null,
        },
      ],
    };

    expect(assertDebugState(co2)).toEqual(co2);
  });
});
