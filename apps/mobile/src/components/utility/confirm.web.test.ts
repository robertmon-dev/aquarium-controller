import { afterEach, describe, expect, it, vi } from "vitest";
import { confirmDestructive } from "./confirm.web";

const request = (onConfirm: () => void, onCancel: () => void) => ({
  title: "Clear the pH latch?",
  message: "Check the pH first.",
  confirmText: "clear the latch",
  cancelText: "cancel",
  onConfirm,
  onCancel,
});

describe("confirmDestructive on the web", () => {
  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it("runs the action once the browser dialog is accepted", () => {
    const confirm = vi.fn(() => true);
    vi.stubGlobal("window", { confirm });
    const onConfirm = vi.fn();
    const onCancel = vi.fn();

    confirmDestructive(request(onConfirm, onCancel));

    expect(confirm).toHaveBeenCalledWith(
      "Clear the pH latch?\n\nCheck the pH first.",
    );
    expect(onConfirm).toHaveBeenCalledOnce();
    expect(onCancel).not.toHaveBeenCalled();
  });

  it("cancels when the dialog is dismissed", () => {
    vi.stubGlobal("window", { confirm: vi.fn(() => false) });
    const onConfirm = vi.fn();
    const onCancel = vi.fn();

    confirmDestructive(request(onConfirm, onCancel));

    expect(onConfirm).not.toHaveBeenCalled();
    expect(onCancel).toHaveBeenCalledOnce();
  });
});
