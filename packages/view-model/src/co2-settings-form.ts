import type { Co2Settings, Co2SettingsPatch } from "@aquarium/api-client";
import type { Translate } from "@aquarium/i18n";
import { z } from "zod";

export const MAX_CO2_OFFSET_MIN = 180;
export const MIN_PH_FLOOR = 5.5;
export const MAX_PH_FLOOR = 7.5;
export const MIN_PH_TRIP_S = 10;
export const MAX_PH_TRIP_S = 600;

const PH_TOLERANCE = 1e-3;

export interface Co2SettingsFormMessages {
  numberRequired: string;
  wholeNumber: string;
  offsetRange: string;
  floorRange: string;
  tripRange: string;
}

export interface Co2SettingsFormValues {
  openBeforeSunriseMin: string;
  closeBeforeSunsetMin: string;
  phFloor: string;
  phTripS: string;
}

export const EMPTY_CO2_SETTINGS_FORM: Co2SettingsFormValues = {
  openBeforeSunriseMin: "",
  closeBeforeSunsetMin: "",
  phFloor: "",
  phTripS: "",
};

export function co2SettingsFormMessages(
  t: Translate,
): Co2SettingsFormMessages {
  return {
    numberRequired: t("co2.validation.numberRequired"),
    wholeNumber: t("co2.validation.wholeNumber"),
    offsetRange: t("co2.validation.offsetRange"),
    floorRange: t("co2.validation.floorRange"),
    tripRange: t("co2.validation.tripRange"),
  };
}

const PLAIN_NUMBER = /^\d+(?:[.,]\d+)?$/;

const decimal = (message: string) =>
  z
    .string()
    .trim()
    .regex(PLAIN_NUMBER, message)
    .transform((value) => Number(value.replace(",", ".")));

const whole = (
  m: Co2SettingsFormMessages,
  min: number,
  max: number,
  rangeMessage: string,
) =>
  decimal(m.numberRequired)
    .refine((value) => Number.isInteger(value), m.wholeNumber)
    .refine((value) => value >= min && value <= max, rangeMessage);

export const co2SettingsFormSchema = (m: Co2SettingsFormMessages) =>
  z.object({
    openBeforeSunriseMin: whole(m, 0, MAX_CO2_OFFSET_MIN, m.offsetRange),
    closeBeforeSunsetMin: whole(m, 0, MAX_CO2_OFFSET_MIN, m.offsetRange),
    phFloor: decimal(m.numberRequired).refine(
      (value) => value >= MIN_PH_FLOOR && value <= MAX_PH_FLOOR,
      m.floorRange,
    ),
    phTripS: whole(m, MIN_PH_TRIP_S, MAX_PH_TRIP_S, m.tripRange),
  });

export type ParsedCo2SettingsForm = z.output<
  ReturnType<typeof co2SettingsFormSchema>
>;

export function toCo2SettingsFormValues(
  settings: Co2Settings,
): Co2SettingsFormValues {
  return {
    openBeforeSunriseMin: String(settings.open_before_sunrise_min),
    closeBeforeSunsetMin: String(settings.close_before_sunset_min),
    phFloor: String(Number(settings.ph_floor.toFixed(2))),
    phTripS: String(settings.ph_trip_s),
  };
}

const changedWhole = (next: number, current: number): number | null =>
  next === current ? null : next;

export function toCo2SettingsPatch(
  parsed: ParsedCo2SettingsForm,
  current: Co2Settings,
): Co2SettingsPatch {
  return {
    open_before_sunrise_min: changedWhole(
      parsed.openBeforeSunriseMin,
      current.open_before_sunrise_min,
    ),
    close_before_sunset_min: changedWhole(
      parsed.closeBeforeSunsetMin,
      current.close_before_sunset_min,
    ),
    ph_floor:
      Math.abs(parsed.phFloor - current.ph_floor) > PH_TOLERANCE
        ? parsed.phFloor
        : null,
    ph_trip_s: changedWhole(parsed.phTripS, current.ph_trip_s),
  };
}

export function isEmptyCo2SettingsPatch(patch: Co2SettingsPatch): boolean {
  return Object.values(patch).every((value) => value === null);
}
