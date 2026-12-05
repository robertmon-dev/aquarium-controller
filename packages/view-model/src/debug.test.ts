import { ApiError, type DebugStateDto } from "@aquarium/api-client";
import { translator } from "@aquarium/i18n";
import { describe, expect, it } from "vitest";
import {
  canSwitch,
  blockerLabel,
  DEBUG_BLOCKERS,
  debugSections,
  describeDebugFailure,
  isDebugMode,
  rgbwChannel,
  runModeState,
  sectionActive,
  switchTarget,
} from "./debug";

const t = translator("en");

const output = (
  group: DebugStateDto["outputs"][number]["group"],
  id: string,
  extra: Partial<DebugStateDto["outputs"][number]> = {},
) => ({
  group,
  id,
  on: false,
  duty_percent: null,
  remaining_s: null,
  fault: null,
  ...extra,
});

const state: DebugStateDto = {
  interlocks: {
    enabled: true,
    blocked: [
      { group: "pumps", id: "return", reason: "sump_low" },
      { group: "pumps", id: "makeup", reason: "reservoir_empty" },
    ],
  },
  outputs: [
    output("pumps", "return"),
    output("pumps", "uv", { on: true, remaining_s: 300 }),
    output("pumps", "makeup", { on: true }),
    output("heaters", "tank", { fault: "the SSR output could not be driven" }),
    output("rgbw", "red", { on: true, duty_percent: 40 }),
  ],
};

describe("debugSections", () => {
  const sections = debugSections(state, t);

  it("keeps the fixed group order and drops empty groups", () => {
    expect(sections.map((s) => s.group)).toEqual(["pumps", "heaters", "rgbw"]);
    expect(sections[0]!.title).toBe("pumps");
  });

  it("names a blocked output and why it is blocked", () => {
    const row = sections[0]!.rows[0]!;
    expect(row.label).toBe("return pump");
    expect(row.state).toBe("blocked");
    expect(row.reason).toBe("sump low");
    expect(canSwitch(row)).toBe(false);
  });

  it("lets a running output be switched off even when blocked", () => {
    const row = sections[0]!.rows[2]!;
    expect(row.state).toBe("on");
    expect(row.reason).toBeNull();
    expect(canSwitch(row)).toBe(true);
  });

  it("shows an output fault", () => {
    const row = sections[1]!.rows[0]!;
    expect(row.state).toBe("fault");
    expect(row.reason).toBe("output error: the SSR output could not be driven");
  });

  it("carries the countdown and the duty", () => {
    expect(sections[0]!.rows[1]!.remainingS).toBe(300);
    expect(sections[2]!.rows[0]!.dutyPercent).toBe(40);
  });

  it("marks a section active while any of its outputs runs", () => {
    expect(sectionActive(sections[0]!)).toBe(true);
    expect(sectionActive(sections[1]!)).toBe(false);
  });

  it("has no blocked rows once the interlocks are off", () => {
    const open = debugSections(
      { ...state, interlocks: { enabled: false, blocked: [] } },
      t,
    );
    expect(open[0]!.rows[0]!.state).toBe("off");
  });
});

describe("targets", () => {
  it("maps a row to its switch path target", () => {
    expect(switchTarget("pumps", "uv")).toEqual({ group: "pumps", id: "uv" });
    expect(switchTarget("sump_light", "light")).toEqual({
      group: "sump_light",
      id: "light",
    });
    expect(switchTarget("rgbw", "red")).toBeNull();
  });

  it("accepts only RGBW channel ids", () => {
    expect(rgbwChannel("white")).toBe("white");
    expect(rgbwChannel("uv")).toBeNull();
  });
});

describe("describeDebugFailure", () => {
  it("translates a 409 blocker", () => {
    const error = new ApiError("status", "device returned 409", 409, "leak");
    expect(describeDebugFailure(error, t)).toBe("leak");
  });

  it("keeps the device reason for other statuses", () => {
    const error = new ApiError(
      "status",
      "device returned 500",
      500,
      "the relay output could not be driven",
    );
    expect(describeDebugFailure(error, t)).toBe(
      "device returned 500: the relay output could not be driven",
    );
  });

  it("falls back to the message", () => {
    expect(describeDebugFailure(new Error("offline"), t)).toBe("offline");
  });
});

describe("co2", () => {
  const sections = debugSections(
    {
      interlocks: {
        enabled: true,
        blocked: [{ group: "co2", id: "valve", reason: "ph_low" }],
      },
      outputs: [
        output("pumps", "return", { on: true }),
        output("co2", "valve"),
      ],
    },
    t,
  );

  it("puts the CO2 valve last with its own label and pH blocker", () => {
    expect(sections.map((s) => s.group)).toEqual(["pumps", "co2"]);
    expect(sections[1]!.title).toBe("CO2");
    const row = sections[1]!.rows[0]!;
    expect(row.label).toBe("CO2 valve");
    expect(row.state).toBe("blocked");
    expect(row.reason).toBe("pH below the floor");
    expect(canSwitch(row)).toBe(false);
  });

  it("switches the valve on its own path", () => {
    expect(switchTarget("co2", "valve")).toEqual({ group: "co2", id: "valve" });
  });

  it("translates a pH blocker from a 409", () => {
    const error = new ApiError(
      "status",
      "device returned 409",
      409,
      "ph_unavailable",
    );
    expect(describeDebugFailure(error, t)).toBe("no pH reading");
  });
});

describe("isDebugMode", () => {
  it("is true only for a debug snapshot", () => {
    expect(isDebugMode({ run_mode: "debug" })).toBe(true);
    expect(isDebugMode({ run_mode: "normal" })).toBe(false);
    expect(isDebugMode({})).toBe(false);
    expect(isDebugMode(undefined)).toBe(false);
  });
});

describe("runModeState", () => {
  it("waits for the first snapshot of a connected device", () => {
    expect(
      runModeState({ connected: true, snapshot: undefined, pending: true }),
    ).toBe("pending");
  });

  it("reads the mode from the snapshot", () => {
    expect(
      runModeState({ connected: true, snapshot: { run_mode: "debug" }, pending: false }),
    ).toBe("debug");
    expect(
      runModeState({ connected: true, snapshot: { run_mode: "normal" }, pending: false }),
    ).toBe("normal");
    expect(
      runModeState({ connected: true, snapshot: {}, pending: false }),
    ).toBe("normal");
  });

  it("falls back to normal without a device or after a failed first read", () => {
    expect(
      runModeState({ connected: false, snapshot: undefined, pending: true }),
    ).toBe("normal");
    expect(
      runModeState({ connected: true, snapshot: undefined, pending: false }),
    ).toBe("normal");
  });
});

describe("blocker labels", () => {
  for (const locale of ["en", "pl"] as const) {
    it(`labels every blocker distinctly in ${locale}`, () => {
      const translate = translator(locale);
      const labels = DEBUG_BLOCKERS.map((reason) =>
        blockerLabel(reason, translate),
      );

      expect(DEBUG_BLOCKERS).toHaveLength(18);
      expect(labels.every((label) => label.trim() !== "")).toBe(true);
      expect(new Set(labels).size).toBe(labels.length);
    });
  }
});

describe("canSwitch", () => {
  const rows = debugSections(
    {
      interlocks: { enabled: true, blocked: [] },
      outputs: [
        output("pumps", "return"),
        output("heaters", "tank", {
          fault: "the SSR output could not be driven",
        }),
      ],
    },
    t,
  ).flatMap((section) => section.rows);

  it("allows an off row", () => {
    expect(rows[0]!.state).toBe("off");
    expect(canSwitch(rows[0]!)).toBe(true);
  });

  it("allows a fault row", () => {
    expect(rows[1]!.state).toBe("fault");
    expect(canSwitch(rows[1]!)).toBe(true);
  });
});
