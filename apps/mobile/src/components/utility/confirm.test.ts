import { beforeEach, describe, expect, it, vi } from "vitest";
import { confirm } from "./confirm";

interface AlertButton {
  text: string;
  style: string;
  onPress: () => void;
}

const alert = vi.hoisted(() =>
  vi.fn<(title: string, message: string, buttons: AlertButton[]) => void>(),
);

vi.mock("react-native", () => ({ Alert: { alert } }));

const request = (onConfirm: () => void, onCancel: () => void) => ({
  title: "Restore the schedule?",
  message: "The schedule is paused.",
  confirmText: "restore",
  cancelText: "cancel",
  onConfirm,
  onCancel,
});

const buttons = (): AlertButton[] => alert.mock.calls[0]![2];

describe("confirm on a phone", () => {
  beforeEach(() => {
    alert.mockClear();
  });

  it("offers an ordinary confirmation by default", () => {
    confirm(request(vi.fn(), vi.fn()));

    expect(alert).toHaveBeenCalledWith(
      "Restore the schedule?",
      "The schedule is paused.",
      expect.anything(),
    );
    expect(buttons().map(({ text, style }) => [text, style])).toEqual([
      ["cancel", "cancel"],
      ["restore", "default"],
    ]);
  });

  it("marks the confirming button destructive only when asked to", () => {
    confirm({ ...request(vi.fn(), vi.fn()), destructive: true });

    expect(buttons().map(({ style }) => style)).toEqual([
      "cancel",
      "destructive",
    ]);
  });

  it("runs the action or the cancellation the user picked", () => {
    const onConfirm = vi.fn();
    const onCancel = vi.fn();
    confirm(request(onConfirm, onCancel));

    buttons()[1]!.onPress();
    expect(onConfirm).toHaveBeenCalledOnce();
    expect(onCancel).not.toHaveBeenCalled();

    buttons()[0]!.onPress();
    expect(onCancel).toHaveBeenCalledOnce();
  });
});
