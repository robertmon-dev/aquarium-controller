import {
  ApiError,
  type Co2MetricsDto,
  type Co2Reason,
  type Co2StatusDto,
} from "@aquarium/api-client";
import { translator } from "@aquarium/i18n";
import { describe, expect, it } from "vitest";
import {
  CO2_REASONS,
  co2CardData,
  co2CardState,
  co2Readings,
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
import { EM_DASH } from "./format";

const t = translator("en");

const metrics: Co2MetricsDto = {
  solenoid_open: false,
  current_ph: 6.85,
  ph_electrode_health: 0.93,
  reason: "outside_window",
  mode: "auto",
  manual_lock: false,
  ph_latched: false,
  available: true,
};

const status: Co2StatusDto = {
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

const view = (
  fromSnapshot: Partial<Co2MetricsDto> = {},
  fromDevice: Partial<Co2StatusDto> | null = {},
) =>
  co2View(
    { ...metrics, ...fromSnapshot },
    fromDevice === null ? null : { ...status, ...fromDevice },
  );

const latch = { tripped_at_epoch_s: null, ph: 6.31 };

describe("co2View", () => {
  it("prefers the live snapshot over the status the device returned earlier", () => {
    const merged = view(
      { reason: "manual_lock", mode: "manual_off", manual_lock: true },
      { open: true, reason: null, mode: "manual_on", manual_lock: false },
    );

    expect(merged.open).toBe(false);
    expect(merged.reason).toBe("manual_lock");
    expect(merged.mode).toBe("manual_off");
    expect(merged.manualLock).toBe(true);
    expect(merged.window).toEqual({ opens_at_min: 330, closes_at_min: 915 });
  });

  it("distinguishes unknown lockout persistence from a confirmed save", () => {
    expect(view({ manual_lock: true }).lockoutUnsaved).toBeNull();
    expect(view({ lockout_unsaved: false }).lockoutUnsaved).toBe(false);
    expect(
      view({ manual_lock: true, lockout_unsaved: true }).lockoutUnsaved,
    ).toBe(true);
  });

  it("shows a latch from the snapshot while the cached status still says open", () => {
    const merged = view(
      { solenoid_open: false, ph_latched: true, reason: "ph_low" },
      { open: true, reason: null, ph_latch: null },
    );

    expect(merged.open).toBe(false);
    expect(merged.phLatched).toBe(true);
    expect(merged.reason).toBe("ph_low");
    expect(merged.latch).toBeNull();
    expect(co2CardState(merged)).toBe("latched");
    expect(co2CardData(merged, t).statusLabel).toBe("pH latch");
  });

  it("takes the latch details from the status only while the snapshot reports a latch", () => {
    expect(
      view({ ph_latched: true, reason: "ph_low" }, { ph_latch: latch }).latch,
    ).toEqual(latch);

    const cleared = view({ ph_latched: false }, { ph_latch: latch });

    expect(cleared.phLatched).toBe(false);
    expect(cleared.latch).toBeNull();
  });

  it("keeps the override time only while the snapshot reports a held valve", () => {
    expect(
      view({ mode: "manual_on" }, { override_expires_in_s: 1800 })
        .overrideExpiresInS,
    ).toBe(1800);
    expect(
      view({ mode: "auto" }, { override_expires_in_s: 1800 })
        .overrideExpiresInS,
    ).toBeNull();
  });

  it("takes the window from the status and the valve fault from the snapshot", () => {
    const merged = view({ fault: "output_error" }, { fault: null });

    expect(merged.fault).toBe("output_error");
    expect(merged.window).toEqual({ opens_at_min: 330, closes_at_min: 915 });
    expect(co2CardState(merged)).toBe("fault");
    expect(co2CardData(merged, t).statusLabel).toBe("valve fault");
  });

  it("drops a valve fault the cached status still reports once the snapshot clears it", () => {
    const merged = view({ fault: null }, { fault: "output_error" });

    expect(merged.fault).toBeNull();
    expect(co2CardState(merged)).toBe("closed");
    expect(co2CardData(merged, t).statusLabel).toBe("closed");
  });

  it("reads a snapshot without the fault field as no fault", () => {
    expect(view({}, { fault: "output_error" }).fault).toBeNull();
    expect(view({ fault: "output_error" }, null).fault).toBe("output_error");
  });

  it("has the state but no details before the status arrives", () => {
    const early = view(
      { ph_latched: true, reason: "ph_low", mode: "manual_off" },
      null,
    );

    expect(early.phLatched).toBe(true);
    expect(early.reason).toBe("ph_low");
    expect(early.latch).toBeNull();
    expect(early.window).toBeNull();
    expect(early.fault).toBeNull();
    expect(early.overrideExpiresInS).toBeNull();
  });

  it("reads a snapshot from older firmware as not running", () => {
    const old = co2View(
      { solenoid_open: true, current_ph: 6.85, ph_electrode_health: 0.93 },
      { ...status, mode: "manual_on", override_expires_in_s: 600 },
    );

    expect(old.available).toBe(false);
    expect(old.reason).toBeNull();
    expect(old.mode).toBe("auto");
    expect(old.manualLock).toBe(false);
    expect(old.phLatched).toBe(false);
    expect(old.overrideExpiresInS).toBeNull();
    expect(co2CardState(old)).toBe("unavailable");
  });

  it("takes pH and electrode health from the snapshot", () => {
    const merged = view();

    expect(merged.ph).toBe(6.85);
    expect(merged.electrodeHealth).toBe(0.93);
  });
});

describe("co2CardState", () => {
  it.each([
    ["unavailable", view({ available: false })],
    ["unavailable", view({ available: false }, { open: true, reason: null })],
    ["fault", view({ solenoid_open: true, fault: "output_error" })],
    ["fault", view({ solenoid_open: true, fault: "output_error" }, null)],
    ["open", view({ solenoid_open: true, reason: null }, { fault: "output_error" })],
    [
      "latched",
      view({ reason: "ph_low", ph_latched: true }, { ph_latch: latch }),
    ],
    ["latched", view({ reason: "ph_low", ph_latched: true }, null)],
    ["locked", view({ reason: "manual_lock", manual_lock: true })],
    ["open", view({ solenoid_open: true, reason: null })],
    ["open", view({ solenoid_open: true, reason: null }, null)],
    ["blocked", view({ reason: "return_off" })],
    ["blocked", view({ reason: "pumps_unsupervised" })],
    ["blocked", view({ reason: "flood_unavailable" })],
    ["blocked", view({ reason: "water_moving", mode: "manual_on" })],
    ["blocked", view({ reason: "system_drained" })],
    ["closed", view({ reason: "outside_window" })],
    ["closed", view({ reason: "outside_window" }, { open: true, reason: null })],
    ["closed", view({ reason: "manual_off", mode: "manual_off" })],
    ["closed", view({ reason: "time_unavailable" })],
  ] as const)("reads %s", (state, merged) => {
    expect(co2CardState(merged)).toBe(state);
  });

  it("puts the pH latch ahead of a manual lock", () => {
    expect(
      co2CardState(
        view({ manual_lock: true, ph_latched: true, reason: "manual_lock" }),
      ),
    ).toBe("latched");
  });

  it("ignores latch details the snapshot no longer backs", () => {
    expect(
      co2CardState(view({}, { reason: "ph_low", ph_latch: latch })),
    ).toBe("closed");
  });
});

describe("reasons", () => {
  it("names every reason in both languages", () => {
    for (const reason of CO2_REASONS) {
      expect(co2ReasonLabel(reason, t)).not.toMatch(/missing/);
      expect(co2ReasonLabel(reason, translator("pl"))).not.toMatch(/missing/);
    }
    expect(co2ReasonLabel("ph_low", translator("pl"))).not.toBe(
      co2ReasonLabel("ph_low", t),
    );
  });

  it("recognises only reasons the firmware sends", () => {
    expect(isCo2Reason("water_moving")).toBe(true);
    expect(isCo2Reason("pumps_unsupervised")).toBe(true);
    expect(isCo2Reason("flood_unavailable")).toBe(true);
    expect(isCo2Reason("system_drained")).toBe(true);
    expect(CO2_REASONS).toHaveLength(15);
    expect(CO2_REASONS.indexOf("flood_unavailable")).toBe(
      CO2_REASONS.indexOf("snapshot_stale") + 1,
    );
    expect(CO2_REASONS.indexOf("ph_unavailable")).toBe(
      CO2_REASONS.indexOf("flood_unavailable") + 1,
    );
    expect(CO2_REASONS.indexOf("pumps_unsupervised")).toBe(
      CO2_REASONS.indexOf("ph_unavailable") + 1,
    );
    expect(isCo2Reason("sump_low")).toBe(false);
    expect(isCo2Reason(undefined)).toBe(false);
  });

  it("treats rules one to twelve as blockers", () => {
    for (const reason of CO2_REASONS.slice(0, 12)) {
      expect(isCo2Blocker(reason)).toBe(true);
    }
    expect(isCo2Blocker("pumps_unsupervised")).toBe(true);
    expect(isCo2Blocker("flood_unavailable")).toBe(true);
    for (const reason of [
      "manual_off",
      "time_unavailable",
      "outside_window",
    ] as const) {
      expect(isCo2Blocker(reason)).toBe(false);
    }
    expect(isCo2Blocker(null)).toBe(false);
  });
});

describe("a reason this client does not know yet", () => {
  const future = "too_dark" as Co2Reason;

  it("keeps the raw name apart from the reasons it can translate", () => {
    const merged = view({ reason: future });

    expect(merged.reason).toBeNull();
    expect(merged.unknownReason).toBe("too_dark");
    expect(view().unknownReason).toBeNull();
    expect(view({ reason: null }).unknownReason).toBeNull();
  });

  it("reads a closed valve as blocked and shows the raw name", () => {
    const merged = view({ reason: future });

    expect(co2CardState(merged)).toBe("blocked");
    expect(
      co2CardData(merged, t).metrics.find((m) => m.label === "why")?.value,
    ).toBe("blocked: too_dark");
    expect(
      co2CardData(merged, translator("pl")).metrics.find(
        (m) => m.label === "powód",
      )?.value,
    ).toBe("zablokowany: too_dark");
  });

  it("still reads an open valve as dosing", () => {
    expect(
      co2CardState(view({ solenoid_open: true, reason: future })),
    ).toBe("open");
  });

  it("leaves the decision to hold the valve open to the device", () => {
    expect(co2Permissions(view({ reason: future }), false).canForceOn).toBe(
      true,
    );
  });

  it("changes the signature like any other reason", () => {
    expect(co2MetricsSignature({ ...metrics, reason: future })).not.toBe(
      co2MetricsSignature(metrics),
    );
  });
});

describe("windows and clocks", () => {
  it("formats a minute of the day", () => {
    expect(formatMinuteOfDay(0)).toBe("00:00");
    expect(formatMinuteOfDay(330)).toBe("05:30");
    expect(formatMinuteOfDay(1439)).toBe("23:59");
  });

  it("formats today's window, or a dash without a clock", () => {
    expect(formatCo2Window({ opens_at_min: 330, closes_at_min: 915 })).toBe(
      "05:30–15:15",
    );
    expect(formatCo2Window(null)).toBe(EM_DASH);
  });

  it("formats a local clock", () => {
    expect(formatClock(new Date(2026, 10, 28, 6, 5))).toBe("06:05");
  });

  it("tells when the latch tripped", () => {
    const at = Math.floor(new Date(2026, 10, 28, 6, 5).getTime() / 1000);

    expect(latchMessage({ tripped_at_epoch_s: at, ph: 6.31 }, t)).toBe(
      "pH fell to 6.31 at 06:05; co2 stays off until you clear the latch",
    );
    expect(latchMessage(latch, t)).toBe(
      "pH fell to 6.31 before the clock was set; co2 stays off until you clear the latch",
    );
  });

  it("still says the latch holds while its details are unknown", () => {
    expect(latchMessage(null, t)).toBe(
      "pH stayed below the floor; co2 stays off until you clear the latch",
    );
  });
});

describe("co2CardData", () => {
  it("lists pH, valve, reason, mode, window and electrode", () => {
    const card = co2CardData(view(), t);

    expect(card.title).toBe("co2");
    expect(card.status).toBe("ok");
    expect(card.statusLabel).toBe("closed");
    expect(card.metrics.map((m) => m.label)).toEqual([
      "pH",
      "valve",
      "why",
      "mode",
      "today's window",
      "electrode",
    ]);
    expect(card.metrics.map((m) => m.value)).toEqual([
      "6.85",
      "closed",
      "outside today's window",
      "photoperiod cycle",
      "05:30–15:15",
      "93%",
    ]);
  });

  it("is degraded while a blocker holds the valve", () => {
    const card = co2CardData(view({ reason: "leak" }), t);

    expect(card.status).toBe("degraded");
    expect(card.statusLabel).toBe("blocked");
    expect(card.metrics.find((m) => m.label === "why")?.value).toBe("leak");
  });

  it("reads as not running without inventing a valve state", () => {
    const card = co2CardData(view({ available: false }, null), t);

    expect(card.status).toBe("off");
    expect(card.statusLabel).toBe("not running");
    expect(card.metrics.find((m) => m.label === "pH")?.value).toBe("6.85");
    for (const label of ["valve", "why", "mode", "today's window"]) {
      expect(card.metrics.find((m) => m.label === label)?.value).toBe(EM_DASH);
    }
  });
});

describe("co2Permissions", () => {
  it("lets the valve be held either way inside the cycle", () => {
    expect(co2Permissions(view(), false)).toEqual({
      canForceOn: true,
      canForceOff: true,
      canResume: false,
      canToggleLock: true,
      canClearLatch: false,
    });
  });

  it("refuses to hold the valve open past a blocker, but still closes it", () => {
    const allowed = co2Permissions(view({ reason: "tank_overflow" }), false);

    expect(allowed.canForceOn).toBe(false);
    expect(allowed.canForceOff).toBe(true);
    expect(
      co2Permissions(view({ reason: "pumps_unsupervised" }), false).canForceOn,
    ).toBe(false);
    expect(
      co2Permissions(view({ reason: "flood_unavailable" }), false).canForceOn,
    ).toBe(false);
  });

  it("goes by the blocker in the snapshot, not the one in the cached status", () => {
    expect(
      co2Permissions(view({ reason: "leak" }, { open: true, reason: null }), false)
        .canForceOn,
    ).toBe(false);
    expect(
      co2Permissions(view({ reason: "outside_window" }, { reason: "leak" }), false)
        .canForceOn,
    ).toBe(true);
  });

  it("offers clearing whenever the snapshot reports the latch", () => {
    expect(
      co2Permissions(
        view({ ph_latched: true, reason: "ph_low" }, { ph_latch: latch }),
        false,
      ).canClearLatch,
    ).toBe(true);
    expect(
      co2Permissions(view({ ph_latched: true, reason: "ph_low" }, null), false)
        .canClearLatch,
    ).toBe(true);
    expect(
      co2Permissions(view({}, { reason: "ph_low", ph_latch: latch }), false)
        .canClearLatch,
    ).toBe(false);
  });

  it("offers the way back to the cycle only while the valve is held", () => {
    expect(
      co2Permissions(
        view({ solenoid_open: true, mode: "manual_on", reason: null }),
        false,
      ).canResume,
    ).toBe(true);
  });

  it("disables everything while busy or not running", () => {
    const none = {
      canForceOn: false,
      canForceOff: false,
      canResume: false,
      canToggleLock: false,
      canClearLatch: false,
    };

    expect(co2Permissions(view(), true)).toEqual(none);
    expect(co2Permissions(view({ available: false }), false)).toEqual(none);
  });
});

describe("describeCo2Failure", () => {
  it("translates the reason from a 409", () => {
    const error = new ApiError(
      "status",
      "device returned 409",
      409,
      "ph_unavailable",
    );

    expect(describeCo2Failure(error, t)).toBe("refused: no pH reading");
  });

  it("says the change would not survive a reboot on a 500", () => {
    const error = new ApiError("status", "device returned 500", 500, "nvs");

    expect(describeCo2Failure(error, t)).toBe(
      "the device could not store it, so it would be lost on reboot",
    );
  });

  it("repeats the reason the device gave for a 400", () => {
    const error = new ApiError(
      "status",
      "device returned 400",
      400,
      "co2 window would be empty in december",
    );

    expect(describeCo2Failure(error, t)).toBe(
      "co2 window would be empty in december",
    );
  });

  it("names a rejected token", () => {
    const error = new ApiError("unauthorized", "nope", 401);

    expect(describeCo2Failure(error, t)).toBe(t("deviceForm.tokenRejected"));
  });

  it("translates the refusal of a window that would never open", () => {
    const error = new ApiError(
      "status",
      "device returned 400",
      400,
      "the CO2 window must open before it closes in every month",
    );

    expect(describeCo2Failure(error, t)).toBe(
      "these offsets would leave a month in which the co2 window does not open before it closes",
    );
    expect(describeCo2Failure(error, translator("pl"))).toBe(
      "przy tych przesunięciach w którymś miesiącu okno CO2 nie otwierałoby się przed zamknięciem",
    );
  });

  it("says the device could not be reached instead of blaming a refusal", () => {
    const error = new ApiError(
      "transport",
      "cannot reach 10.0.0.2",
      undefined,
      "TypeError: Failed to fetch",
    );

    expect(co2Failure(error, t)).toEqual({
      title: "no connection to the device",
      message:
        "the device did not answer, so it is not known whether the command arrived",
    });
    expect(co2Failure(error, translator("pl"))).toEqual({
      title: "brak połączenia z urządzeniem",
      message:
        "urządzenie nie odpowiedziało, więc nie wiadomo, czy polecenie dotarło",
    });
  });

  it("warns that an answer it could not read may still mean the change went in", () => {
    const error = new ApiError(
      "malformed",
      "device co2 status is missing or malformed fields: mode",
      undefined,
      "mode",
    );

    expect(co2Failure(error, t)).toEqual({
      title: "the device's answer could not be read",
      message:
        "the change may have been applied; check the state before trying again",
    });
    expect(co2Failure(error, translator("pl"))).toEqual({
      title: "nie udało się odczytać odpowiedzi urządzenia",
      message:
        "zmiana mogła zostać zastosowana; sprawdź stan przed kolejną próbą",
    });
  });

  it("titles a refusal as a refusal, or the way the caller names it", () => {
    const error = new ApiError(
      "status",
      "device returned 409",
      409,
      "ph_unavailable",
    );

    expect(co2Failure(error, t)).toEqual({
      title: "the device refused that",
      message: "refused: no pH reading",
    });
    expect(co2Failure(error, t, "the co2 settings were not saved").title).toBe(
      "the co2 settings were not saved",
    );
    expect(co2Failure(new Error("offline"), t)).toEqual({
      title: "the device refused that",
      message: "offline",
    });
  });

  it("keeps an unknown 409 body and plain errors as they are", () => {
    const error = new ApiError("status", "device returned 409", 409, "nope");

    expect(describeCo2Failure(error, t)).toBe("nope");
    expect(describeCo2Failure(new Error("offline"), t)).toBe("offline");
  });
});

describe("co2OverrideDurations", () => {
  it("offers only durations the device accepts", () => {
    const seconds = co2OverrideDurations(t).map((choice) => choice.seconds);

    expect(seconds).toEqual([900, 3600, 14_400]);
    expect(Math.max(...(seconds as number[]))).toBe(MAX_CO2_OVERRIDE_S);
  });
});

describe("co2MetricsSignature", () => {
  it("changes when the valve state in the snapshot changes, not with the pH", () => {
    expect(co2MetricsSignature({ ...metrics, current_ph: 6.7 })).toBe(
      co2MetricsSignature(metrics),
    );
    expect(co2MetricsSignature({ ...metrics, manual_lock: true })).not.toBe(
      co2MetricsSignature(metrics),
    );
    expect(
      co2MetricsSignature({ ...metrics, lockout_unsaved: true }),
    ).not.toBe(co2MetricsSignature(metrics));
    expect(
      co2MetricsSignature({
        ...metrics,
        solenoid_open: false,
        ph_latched: true,
        reason: "ph_low",
      }),
    ).not.toBe(co2MetricsSignature({ ...metrics, solenoid_open: true }));
  });

  it("changes when the valve fault appears or clears", () => {
    expect(co2MetricsSignature({ ...metrics, fault: "output_error" })).not.toBe(
      co2MetricsSignature(metrics),
    );
    expect(co2MetricsSignature({ ...metrics, fault: null })).toBe(
      co2MetricsSignature(metrics),
    );
  });
});

describe("co2Readings", () => {
  const metrics: Co2MetricsDto = {
    solenoid_open: false,
    current_ph: 6.85,
    ph_electrode_health: 0.94,
    available: false,
  };

  it("keeps the pH and electrode readings while control is not running", () => {
    expect(co2Readings(co2View(metrics, null), t)).toEqual([
      { label: "pH", value: "6.85" },
      { label: "electrode", value: "94%" },
    ]);
  });

  it("matches the readings on the full card", () => {
    const view = co2View({ ...metrics, available: true }, null);
    const card = co2CardData(view, t).metrics;

    expect(co2Readings(view, t)).toEqual([card[0], card.at(-1)]);
  });

  it("dashes missing readings", () => {
    expect(
      co2Readings(
        co2View({ ...metrics, current_ph: null, ph_electrode_health: null }, null),
        t,
      ).map((reading) => reading.value),
    ).toEqual([EM_DASH, EM_DASH]);
  });
});
