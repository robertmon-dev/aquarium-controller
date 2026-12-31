import type { IncidentDto, IncidentsDto } from "@aquarium/api-client";
import { memoryAdapter } from "@aquarium/i18n/adapter";
import { LocaleProvider } from "@aquarium/i18n/use-locale";
import { cleanup, renderHook } from "@testing-library/react";
import type { ReactNode } from "react";
import { toast } from "react-toastify";
import { afterEach, expect, it, vi } from "vitest";
import { useIncidentToasts } from "./use-incident-toasts";

vi.mock("react-toastify", () => ({ toast: Object.assign(vi.fn(), { dismiss: vi.fn() }) }));

afterEach(() => {
  cleanup();
  vi.mocked(toast).mockClear();
  vi.mocked(toast.dismiss).mockClear();
});

function incident(
  id: number,
  kind: IncidentDto["kind"],
  ended: boolean,
  status: IncidentDto["status"] = "unread",
): IncidentDto {
  return {
    id,
    kind,
    subject: null,
    severity: kind === "leak" || kind === "flood_lockout" ? "critical" : "warning",
    run_mode: "normal",
    started_at_epoch_s: 1_750_000_000,
    ended_at_epoch_s: ended ? 1_750_000_600 : null,
    end_known: true,
    peak_celsius: null,
    last_reading_at_epoch_s: null,
    last_celsius: null,
    status,
  };
}

const dto = (active: IncidentDto[], history: IncidentDto[] = []): IncidentsDto => ({
  unread: active.length + history.length,
  active,
  history,
});

function watch(first: IncidentsDto | undefined) {
  const wrapper = ({ children }: { children: ReactNode }) => (
    <LocaleProvider adapter={memoryAdapter({ stored: "en", system: "en" })}>{children}</LocaleProvider>
  );
  return renderHook((data: IncidentsDto | undefined) => useIncidentToasts(data), {
    wrapper,
    initialProps: first,
  });
}

it("stays quiet about what was already there when the page opened", () => {
  const view = watch(undefined);
  view.rerender(dto([incident(2, "leak", false)], [incident(1, "telemetry_missing", true)]));
  expect(toast).not.toHaveBeenCalled();
});

it("announces a new active incident and keeps a leak on screen", () => {
  const view = watch(dto([]));
  view.rerender(dto([incident(5, "leak", false)]));
  expect(toast).toHaveBeenCalledWith("Leak", {
    type: "error",
    toastId: "incident-5",
    autoClose: false,
  });
});

it("keeps the pump lockout on screen", () => {
  const view = watch(dto([]));
  view.rerender(dto([incident(6, "flood_lockout", false)]));
  expect(toast).toHaveBeenCalledWith("Pump lockout", {
    type: "error",
    toastId: "incident-6",
    autoClose: false,
  });
});

it("announces when an active incident ends", () => {
  const view = watch(dto([incident(1, "telemetry_missing", false)]));
  view.rerender(dto([], [incident(1, "telemetry_missing", true)]));
  expect(toast.dismiss).toHaveBeenCalledWith("incident-1");
  expect(toast).toHaveBeenCalledWith("Resolved: No telemetry", {
    type: "success",
    toastId: "incident-1-ended",
  });
});

it("gives a warning its tone without keeping it on screen", () => {
  const view = watch(dto([]));
  view.rerender(dto([incident(2, "telemetry_missing", false)]));
  expect(toast).toHaveBeenCalledWith("No telemetry", {
    type: "warning",
    toastId: "incident-2",
  });
});

it("does not announce the same data twice", () => {
  const view = watch(dto([]));
  const next = dto([incident(2, "telemetry_missing", false)]);
  view.rerender(next);
  view.rerender({ ...next });
  expect(toast).toHaveBeenCalledTimes(1);
});

it("skips a new incident that arrives already read", () => {
  const view = watch(dto([]));
  view.rerender(dto([incident(3, "telemetry_missing", false, "read")]));
  expect(toast).not.toHaveBeenCalled();
});
