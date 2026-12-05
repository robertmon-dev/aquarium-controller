import type { NotificationInboxDto } from "@aquarium/api-client";
import { memoryAdapter } from "@aquarium/i18n/adapter";
import { LocaleProvider } from "@aquarium/i18n/use-locale";
import { cleanup, renderHook } from "@testing-library/react";
import type { ReactNode } from "react";
import { toast } from "react-toastify";
import { afterEach, expect, it, vi } from "vitest";
import { useNotificationToasts } from "./use-notification-toasts";

vi.mock("react-toastify", () => ({ toast: vi.fn() }));

afterEach(() => {
  cleanup();
  vi.mocked(toast).mockClear();
});

type Entry = NotificationInboxDto["items"][number];

function entry(id: number, kind: Entry["kind"], status: Entry["status"] = "unread"): Entry {
  return { id, kind, status, celsius: null, subject: null, run_mode: "normal", created_at_epoch_s: 1_750_000_000 };
}

const inbox = (...items: Entry[]): NotificationInboxDto => ({ unread: items.length, items });

function watch(first: NotificationInboxDto | undefined) {
  const wrapper = ({ children }: { children: ReactNode }) => (
    <LocaleProvider adapter={memoryAdapter({ stored: "en", system: "en" })}>{children}</LocaleProvider>
  );
  return renderHook((data: NotificationInboxDto | undefined) => useNotificationToasts(data), { wrapper, initialProps: first });
}

const shown = () => vi.mocked(toast).mock.calls.map(([message, options]) => [message, options?.type]);

it("stays quiet about what was already there when the page opened", () => {
  const view = watch(undefined);
  view.rerender(inbox(entry(2, "leak_detected"), entry(1, "telemetry_missing")));
  expect(shown()).toEqual([]);
});

it("announces every new unread notification once, oldest first", () => {
  const view = watch(inbox(entry(1, "telemetry_missing")));
  const next = inbox(entry(3, "telemetry_restored"), entry(2, "temperature_high"), entry(1, "telemetry_missing"));
  view.rerender(next);
  view.rerender({ ...next });
  expect(shown()).toEqual([
    ["Water too warm", "warning"],
    ["Telemetry restored", "success"],
  ]);
});

it("announces the first alert of an empty history and keeps a leak on screen", () => {
  const view = watch(inbox());
  view.rerender(inbox(entry(1, "leak_detected")));
  expect(shown()).toEqual([["Leak detected", "error"]]);
  expect(vi.mocked(toast).mock.calls[0]?.[1]?.autoClose).toBe(false);
});

it("skips notifications that arrive already read", () => {
  const view = watch(inbox());
  view.rerender(inbox(entry(1, "ph_latched", "read")));
  expect(shown()).toEqual([]);
});
