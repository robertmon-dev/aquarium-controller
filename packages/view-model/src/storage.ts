import type { TankTelemetryDto } from "@aquarium/api-client";
import type { Translate, TranslationKey } from "@aquarium/i18n";

type HealthSnapshot = Pick<TankTelemetryDto, "system_health">;

const recordNames = new Map<string, TranslationKey>(
  Object.entries({
    heat_rec: "storage.record.heat_rec",
    light_rec: "storage.record.light_rec",
    cal_rec: "storage.record.cal_rec",
    co2_settings: "storage.record.co2_settings",
    co2_lockout: "storage.record.co2_lockout",
    pump_cfg: "storage.record.pump_cfg",
    pump_ovr: "storage.record.pump_ovr",
    pump_op: "storage.record.pump_op",
    pump_rt: "storage.record.pump_rt",
    pump_last: "storage.record.pump_last",
    pump_hold: "storage.record.pump_hold",
    res_cfg: "storage.record.res_cfg",
    res_rt: "storage.record.res_rt",
  } satisfies Record<string, TranslationKey>),
);

export function hasCalibrationStorageFault(
  snapshot: HealthSnapshot | undefined,
): boolean {
  return (
    snapshot?.system_health.storage_records?.some(
      ({ record }) => record === "cal_rec",
    ) ?? false
  );
}

export function storageNotice(snapshot: HealthSnapshot, t: Translate) {
  const records = snapshot.system_health.storage_records;
  if (!records?.length) return null;

  const names = records.map(({ record }) => {
    const key = recordNames.get(record);
    return key ? t(key) : record;
  });

  return {
    title: t("storage.title"),
    body: t("storage.body", { records: names.join(", ") }),
    overrides: records.some(({ record }) => record === "pump_ovr")
      ? t("storage.overridesLost")
      : null,
  };
}
