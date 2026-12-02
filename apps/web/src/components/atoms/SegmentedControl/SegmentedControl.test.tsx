import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, expect, it, vi } from "vitest";
import { SegmentedControl } from "./SegmentedControl";

afterEach(cleanup);

const segments = [
  { value: "on", label: "On" },
  { value: "off", label: "Off" },
] as const;

function control(disabled = false) {
  const onSelect = vi.fn();
  render(
    <SegmentedControl ariaLabel="Browser" segments={segments} selected="on" onSelect={onSelect} disabled={disabled} />,
  );
  const radio = (name: string) => screen.getByRole<HTMLButtonElement>("radio", { name });
  return { onSelect, radio };
}

it("is a radio group with one tab stop on the selected option", () => {
  const { radio } = control();
  screen.getByRole("radiogroup", { name: "Browser" });
  expect([radio("On").getAttribute("aria-checked"), radio("Off").getAttribute("aria-checked")]).toEqual(["true", "false"]);
  expect([radio("On").tabIndex, radio("Off").tabIndex]).toEqual([0, -1]);
});

it("selects with a click, also on the option already selected", () => {
  const { onSelect, radio } = control();
  fireEvent.click(radio("On"));
  fireEvent.click(radio("Off"));
  expect(onSelect.mock.calls).toEqual([["on"], ["off"]]);
});

it("moves with the arrow keys and wraps around", () => {
  const { onSelect, radio } = control();
  fireEvent.keyDown(radio("On"), { key: "ArrowRight" });
  expect(document.activeElement).toBe(radio("Off"));
  fireEvent.keyDown(radio("On"), { key: "ArrowLeft" });
  expect(onSelect.mock.calls).toEqual([["off"], ["off"]]);
});

it("ignores clicks and keys while disabled", () => {
  const { onSelect, radio } = control(true);
  fireEvent.click(radio("Off"));
  fireEvent.keyDown(radio("On"), { key: "ArrowRight" });
  expect(onSelect).not.toHaveBeenCalled();
});
