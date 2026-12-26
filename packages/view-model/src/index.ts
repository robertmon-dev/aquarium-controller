export type {
  BadgeVariant,
  ChipVariant,
  Metric,
  StatusTone,
  StreamState,
  TextDisplayState,
} from "./semantics";

export {
  EM_DASH,
  formatCelsius,
  formatDuration,
  formatHeap,
  formatStack,
  formatLitresPerHour,
  formatPercent,
  formatChannelLevels,
  formatMicrosiemens,
  formatPh,
  formatPpm,
  formatRssi,
  wifiBadge,
  wifiMetric,
} from "./format";

export {
  atoCard,
  filtrationCard,
  lightingCard,
  pumpsCard,
  RATED_MAX_PPM,
  systemCard,
  tdsCard,
  temperatureCard,
} from "./cards";
export type { CardData, HeroCardData } from "./cards";

export { isWaterLevelRole, SENSOR_NAMES, waterLevelCard } from "./water-level";
export type { WaterLevelCardData, WaterLevelChip } from "./water-level";
export { waterLevelSchematic } from "./water-level-schematic";
export type {
  ChamberFill,
  ChamberId,
  FloatMarkerState,
  LevelPoint,
  ProbeZone,
  SchematicChamber,
  SchematicFloat,
  SchematicProbe,
  SchematicProbeState,
  SchematicSensor,
  SensorState,
  WaterLevelSchematicData,
} from "./water-level-schematic";
export { floatsCard, FLOAT_NAMES } from "./floats";
export type { FloatRole } from "./floats";

export {
  CHANNEL_KEYS,
  channelLabels,
  channelRequest,
  durationChoices,
  LIGHTING_PROFILES,
  lightingRefusal,
  profileRequest,
  sumpLightDurations,
  tickCountdown,
} from "./lighting-request";
export type { DurationChoice } from "./lighting-request";

export { streamBadge } from "./stream-badge";

export { useCountdown } from "./use-countdown";
export { remainingSeconds } from "./countdown";
export { useDeadlineCountdown } from "./use-deadline-countdown";

export { initialStreamState, streamReducer } from "./stream-reducer";
export type { StreamAction, StreamStatus } from "./stream-reducer";

export { initialLightingState, lightingReducer } from "./lighting-reducer";
export type {
  LightingAction,
  LightingMode,
  LightingState,
} from "./lighting-reducer";

export { useOverrideControl } from "./use-override-control";
export type { OverrideControl } from "./use-override-control";

export { initialProbe, probeReducer } from "./probe-reducer";
export type { ProbeAction, ProbeState, ProbeTrigger } from "./probe-reducer";
export { describeProbeFailure } from "./probe-failure";
export { useDeviceProbe } from "./use-device-probe";
export type { DeviceProbe } from "./use-device-probe";

export { useTelemetryStream } from "./use-telemetry-stream";

export {
  advanceProbeSamples,
  appendSample,
  canCapturePh,
  canUseTdsReading,
  PROBE_FRESHNESS_SECONDS,
  probeAge,
  probeStability,
  STABILITY_SPREAD_VOLTS,
  STABILITY_WINDOW,
  tdsFactorFromReference,
} from "./probe-calibration";
export type {
  PhCaptureInput,
  ProbeStability,
  TdsFactorInput,
  TdsReferenceInput,
} from "./probe-calibration";

export { useProbeSamples } from "./use-probe-samples";
export type { ProbeSamples, ProbeVoltageReading } from "./use-probe-samples";
export { describeCalibrationFailure } from "./calibration-failure";

export { canResetFlood, floodCard, floodMessage } from "./flood";
export { hasCalibrationStorageFault, storageNotice } from "./storage";
export { loopLabel, resetLabel, watchdogCard } from "./watchdog";

export {
  CO2_DEFAULT_OVERRIDE_S,
  CO2_REASONS,
  co2CardData,
  co2Readings,
  co2CardState,
  co2Failure,
  co2MetricsSignature,
  co2OverrideDurations,
  co2Permissions,
  co2ReasonLabel,
  co2View,
  describeCo2Failure,
  formatClock,
  formatCo2Window,
  formatMinuteOfDay,
  isCo2Blocker,
  isCo2Reason,
  latchMessage,
  MAX_CO2_OVERRIDE_S,
} from "./co2";
export type {
  Co2CardState,
  Co2Failure,
  Co2Permissions,
  Co2View,
} from "./co2";
export {
  co2SettingsFormMessages,
  co2SettingsFormSchema,
  EMPTY_CO2_SETTINGS_FORM,
  isEmptyCo2SettingsPatch,
  MAX_CO2_OFFSET_MIN,
  MAX_PH_FLOOR,
  MAX_PH_TRIP_S,
  MIN_PH_FLOOR,
  MIN_PH_TRIP_S,
  toCo2SettingsFormValues,
  toCo2SettingsPatch,
} from "./co2-settings-form";
export type {
  Co2SettingsFormMessages,
  Co2SettingsFormValues,
  ParsedCo2SettingsForm,
} from "./co2-settings-form";
export { useCo2Control } from "./use-co2-control";
export type { Co2Control } from "./use-co2-control";
export {
  activeDetail,
  diagnosticsTarget,
  filterBySeverity,
  groupByDay,
  historyDetail,
  incidentTitle,
  lastingSince,
  type DiagnosticsTarget,
  type SeverityFilter,
} from "./incidents";
export { useNowS } from "./use-now";
export {
  blockerLabel,
  canSwitch,
  DEBUG_BLOCKERS,
  DEBUG_GROUPS,
  debugSections,
  describeDebugFailure,
  isDebugMode,
  rgbwChannel,
  runModeState,
  sectionActive,
  switchTarget,
} from "./debug";
export type {
  DebugControlState,
  DebugRow,
  DebugSection,
  RunModeState,
} from "./debug";
export { useDebugMode, useRunMode } from "./use-debug-mode";
export { useDebugControl } from "./use-debug-control";
export type { DebugControl } from "./use-debug-control";
