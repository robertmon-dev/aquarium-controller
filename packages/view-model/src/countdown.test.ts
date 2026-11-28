import { describe, expect, it } from "vitest";
import { remainingSeconds } from "./countdown";

const ANCHOR = 1_796_380_000_000;

describe("remainingSeconds", () => {
  it("has nothing to count without an expiry", () => {
    expect(remainingSeconds(null, ANCHOR, ANCHOR + 5_000)).toBeNull();
  });

  it("starts at the time the device reported", () => {
    expect(remainingSeconds(3600, ANCHOR, ANCHOR)).toBe(3600);
  });

  it("follows the clock, not the number of ticks", () => {
    expect(remainingSeconds(3600, ANCHOR, ANCHOR + 600_000)).toBe(3000);
    expect(remainingSeconds(3600, ANCHOR, ANCHOR + 600_400)).toBe(3000);
    expect(remainingSeconds(3600, ANCHOR, ANCHOR + 601_000)).toBe(2999);
  });

  it("starts over when the same time arrives with a newer anchor", () => {
    const later = ANCHOR + 600_000;

    expect(remainingSeconds(3600, ANCHOR, later)).toBe(3000);
    expect(remainingSeconds(3600, later, later)).toBe(3600);
  });

  it("stops at zero once the deadline has passed", () => {
    expect(remainingSeconds(60, ANCHOR, ANCHOR + 60_000)).toBe(0);
    expect(remainingSeconds(60, ANCHOR, ANCHOR + 7_200_000)).toBe(0);
  });

  it("never shows more than the device reported", () => {
    expect(remainingSeconds(60, ANCHOR, ANCHOR - 900)).toBe(60);
  });
});
