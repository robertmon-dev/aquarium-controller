import type { KeyboardEvent } from "react";
import "./SegmentedControl.scss";

export interface Segment<T extends string> {
  value: T;
  label: string;
  tone?: "success" | "danger";
}

export interface SegmentedControlProps<T extends string> {
  segments: readonly Segment<T>[];
  selected: T;
  onSelect: (value: T) => void;
  ariaLabel: string;
  size?: "sm" | "md";
  disabled?: boolean;
  fullWidth?: boolean;
  describedBy?: string | undefined;
}

const ARROWS: Partial<Record<string, number>> = {
  ArrowRight: 1,
  ArrowDown: 1,
  ArrowLeft: -1,
  ArrowUp: -1,
};

export function SegmentedControl<T extends string>({
  segments,
  selected,
  onSelect,
  ariaLabel,
  size = "md",
  disabled = false,
  fullWidth = false,
  describedBy,
}: SegmentedControlProps<T>) {
  function move(event: KeyboardEvent<HTMLDivElement>) {
    const step = ARROWS[event.key];
    if (!step || disabled) return;
    event.preventDefault();
    const current = segments.findIndex((segment) => segment.value === selected);
    const index = (current + step + segments.length) % segments.length;
    const next = segments[index];
    if (!next) return;
    event.currentTarget.querySelectorAll("button")[index]?.focus();
    onSelect(next.value);
  }

  return (
    <div
      className={`segmented segmented--${size}${fullWidth ? " segmented--full" : ""}`}
      role="radiogroup"
      aria-label={ariaLabel}
      aria-describedby={describedBy}
      onKeyDown={move}
    >
      {segments.map((segment) => {
        const checked = segment.value === selected;

        return (
          <button
            key={segment.value}
            type="button"
            role="radio"
            aria-checked={checked}
            tabIndex={checked ? 0 : -1}
            disabled={disabled}
            className={segment.tone ? `segmented__item segmented__item--${segment.tone}` : "segmented__item"}
            onClick={() => onSelect(segment.value)}
          >
            {segment.label}
          </button>
        );
      })}
    </div>
  );
}
