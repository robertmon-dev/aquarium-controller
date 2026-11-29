import { describe, expect, it } from "vitest";
import { assertCo2Settings, assertCo2Status } from "./co2-schema";

const status = {
  open: false,
  reason: "ph_low",
  mode: "auto",
  override_expires_in_s: null,
  manual_lock: false,
  ph_latch: { tripped_at_epoch_s: 1_796_380_000, ph: 6.31 },
  lockout_unsaved: false,
  window: { opens_at_min: 330, closes_at_min: 915 },
  fault: null,
};

const settings = {
  open_before_sunrise_min: 60,
  close_before_sunset_min: 60,
  ph_floor: 6.400000095367432,
  ph_trip_s: 60,
};

describe("assertCo2Status", () => {
  it("accepts a well-formed status", () => {
    expect(assertCo2Status(status)).toEqual(status);
  });

  it("accepts a latch that tripped before the clock was set and no window", () => {
    const early = {
      ...status,
      ph_latch: { tripped_at_epoch_s: null, ph: 6.2 },
      window: null,
    };

    expect(assertCo2Status(early)).toEqual(early);
  });

  it("accepts a held valve with a valve fault", () => {
    const held = {
      ...status,
      open: true,
      reason: null,
      mode: "manual_on",
      override_expires_in_s: 3600,
      ph_latch: null,
      fault: "output_error",
    };

    expect(assertCo2Status(held)).toEqual(held);
  });

  it("accepts a reason this client does not know yet", () => {
    expect(assertCo2Status({ ...status, reason: "too_dark" }).reason).toBe(
      "too_dark",
    );
  });

  it("rejects a reason that is empty or not a string", () => {
    expect(() => assertCo2Status({ ...status, reason: "" })).toThrow(/reason/);
    expect(() => assertCo2Status({ ...status, reason: 7 })).toThrow(/reason/);
  });

  it("names the field that is wrong", () => {
    expect(() => assertCo2Status({ ...status, mode: "turbo" })).toThrow(
      /mode/,
    );
    expect(() =>
      assertCo2Status({ ...status, ph_latch: { tripped_at_epoch_s: null } }),
    ).toThrow(/ph_latch\.ph/);
    expect(() => assertCo2Status({ ...status, fault: "on_fire" })).toThrow(
      /fault/,
    );
  });
});

describe("assertCo2Settings", () => {
  it("accepts the stored settings", () => {
    expect(assertCo2Settings(settings)).toEqual(settings);
  });

  it("rejects settings with a missing field", () => {
    const { ph_trip_s, ...partial } = settings;
    void ph_trip_s;

    expect(() => assertCo2Settings(partial)).toThrow(/ph_trip_s/);
  });
});
