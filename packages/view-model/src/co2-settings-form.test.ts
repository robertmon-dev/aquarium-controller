import type { Co2Settings } from "@aquarium/api-client";
import { translator } from "@aquarium/i18n";
import { describe, expect, it } from "vitest";
import {
  co2SettingsFormMessages,
  co2SettingsFormSchema,
  isEmptyCo2SettingsPatch,
  toCo2SettingsFormValues,
  toCo2SettingsPatch,
  type Co2SettingsFormValues,
} from "./co2-settings-form";

const messages = co2SettingsFormMessages(translator("en"));
const schema = co2SettingsFormSchema(messages);

const current: Co2Settings = {
  open_before_sunrise_min: 60,
  close_before_sunset_min: 60,
  ph_floor: 6.400000095367432,
  ph_trip_s: 60,
};

const values = (
  overrides: Partial<Co2SettingsFormValues> = {},
): Co2SettingsFormValues => ({
  openBeforeSunriseMin: "60",
  closeBeforeSunsetMin: "60",
  phFloor: "6.4",
  phTripS: "60",
  ...overrides,
});

const firstMessage = (overrides: Partial<Co2SettingsFormValues>) => {
  const parsed = schema.safeParse(values(overrides));
  return parsed.success ? null : (parsed.error.issues[0]?.message ?? null);
};

describe("co2SettingsFormSchema", () => {
  it("accepts the defaults", () => {
    expect(schema.safeParse(values()).success).toBe(true);
  });

  it("accepts a comma as the decimal separator, because phone keyboards offer it", () => {
    const parsed = schema.safeParse(values({ phFloor: "6,2" }));

    expect(parsed.success).toBe(true);
    if (parsed.success) expect(parsed.data.phFloor).toBeCloseTo(6.2);
  });

  it("accepts the edges the device accepts", () => {
    expect(
      schema.safeParse(
        values({
          openBeforeSunriseMin: "0",
          closeBeforeSunsetMin: "180",
          phFloor: "5.5",
          phTripS: "600",
        }),
      ).success,
    ).toBe(true);
    expect(
      schema.safeParse(values({ phFloor: "7.5", phTripS: "10" })).success,
    ).toBe(true);
  });

  it("rejects an offset past three hours", () => {
    expect(firstMessage({ openBeforeSunriseMin: "181" })).toBe(
      messages.offsetRange,
    );
    expect(firstMessage({ closeBeforeSunsetMin: "999" })).toBe(
      messages.offsetRange,
    );
  });

  it("rejects a fractional number of minutes or seconds", () => {
    expect(firstMessage({ openBeforeSunriseMin: "30.5" })).toBe(
      messages.wholeNumber,
    );
    expect(firstMessage({ phTripS: "60,5" })).toBe(messages.wholeNumber);
  });

  it("rejects a pH floor outside 5.5–7.5", () => {
    expect(firstMessage({ phFloor: "5.4" })).toBe(messages.floorRange);
    expect(firstMessage({ phFloor: "7.6" })).toBe(messages.floorRange);
  });

  it("rejects a trip time outside 10–600 s", () => {
    expect(firstMessage({ phTripS: "9" })).toBe(messages.tripRange);
    expect(firstMessage({ phTripS: "601" })).toBe(messages.tripRange);
  });

  it("rejects an empty field and text where a number belongs", () => {
    expect(firstMessage({ phFloor: "" })).toBe(messages.numberRequired);
    expect(firstMessage({ phTripS: "abc" })).toBe(messages.numberRequired);
  });
});

describe("number fields", () => {
  it.each(["1e2", "0x10", "6 0", "60.5.1", "+60", "-60", ".5", "60.", "6,,0"])(
    "do not take %s for a number",
    (text) => {
      for (const name of ["phTripS", "phFloor"] as const) {
        expect(firstMessage({ [name]: text })).toBe(messages.numberRequired);
      }
    },
  );

  it("take digits with spaces around them", () => {
    const parsed = schema.safeParse(
      values({ phFloor: " 6,25 ", phTripS: " 090 " }),
    );

    expect(parsed.success).toBe(true);
    if (parsed.success) {
      expect(parsed.data.phFloor).toBeCloseTo(6.25);
      expect(parsed.data.phTripS).toBe(90);
    }
  });
});

describe("toCo2SettingsFormValues", () => {
  it("shows the pH floor the way it was typed, not as a widened f32", () => {
    expect(toCo2SettingsFormValues(current)).toEqual(values());
  });
});

describe("toCo2SettingsPatch", () => {
  const parse = (overrides: Partial<Co2SettingsFormValues> = {}) => {
    const parsed = schema.safeParse(values(overrides));
    if (!parsed.success) throw new Error("fixture does not validate");
    return parsed.data;
  };

  it("sends nothing when nothing changed, even against a widened f32", () => {
    expect(toCo2SettingsPatch(parse(), current)).toEqual({
      open_before_sunrise_min: null,
      close_before_sunset_min: null,
      ph_floor: null,
      ph_trip_s: null,
    });
  });

  it("sends only the fields that changed", () => {
    expect(
      toCo2SettingsPatch(
        parse({ closeBeforeSunsetMin: "45", phTripS: "120" }),
        current,
      ),
    ).toEqual({
      open_before_sunrise_min: null,
      close_before_sunset_min: 45,
      ph_floor: null,
      ph_trip_s: 120,
    });
  });

  it("sends a new pH floor", () => {
    expect(toCo2SettingsPatch(parse({ phFloor: "6.2" }), current).ph_floor).toBe(
      6.2,
    );
  });

  it("tells a patch that changes nothing from one that does", () => {
    expect(isEmptyCo2SettingsPatch(toCo2SettingsPatch(parse(), current))).toBe(
      true,
    );
    expect(
      isEmptyCo2SettingsPatch(
        toCo2SettingsPatch(parse({ phFloor: "6,40" }), current),
      ),
    ).toBe(true);
    expect(
      isEmptyCo2SettingsPatch(
        toCo2SettingsPatch(parse({ openBeforeSunriseMin: "0" }), current),
      ),
    ).toBe(false);
  });
});
