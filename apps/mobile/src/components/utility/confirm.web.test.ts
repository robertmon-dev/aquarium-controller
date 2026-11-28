import { afterEach, describe, expect, it, vi } from "vitest";
import { confirm } from "./confirm.web";

const request = (onConfirm: () => void, onCancel: () => void) => ({
  title: "Clear the pH latch?",
  message: "Check the pH first.",
  confirmText: "clear the latch",
  cancelText: "cancel",
  onConfirm,
  onCancel,
});

describe("confirm on the web", () => {
  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it("runs the action once the browser dialog is accepted", () => {
    const ask = vi.fn(() => true);
    vi.stubGlobal("window", { confirm: ask });
    const onConfirm = vi.fn();
    const onCancel = vi.fn();

    confirm(request(onConfirm, onCancel));

    expect(ask).toHaveBeenCalledWith(
      "Clear the pH latch?\n\nCheck the pH first.",
    );
    expect(onConfirm).toHaveBeenCalledOnce();
    expect(onCancel).not.toHaveBeenCalled();
  });

  it("cancels when the dialog is dismissed", () => {
    vi.stubGlobal("window", { confirm: vi.fn(() => false) });
    const onConfirm = vi.fn();
    const onCancel = vi.fn();

    confirm(request(onConfirm, onCancel));

    expect(onConfirm).not.toHaveBeenCalled();
    expect(onCancel).toHaveBeenCalledOnce();
  });

  it("asks the same way whether or not the action is destructive", () => {
    const ask = vi.fn(() => true);
    vi.stubGlobal("window", { confirm: ask });
    const onConfirm = vi.fn();

    confirm({ ...request(onConfirm, vi.fn()), destructive: true });

    expect(ask).toHaveBeenCalledWith(
      "Clear the pH latch?\n\nCheck the pH first.",
    );
    expect(onConfirm).toHaveBeenCalledOnce();
  });
});
