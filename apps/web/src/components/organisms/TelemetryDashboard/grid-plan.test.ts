import { describe, expect, it } from "vitest";
import { planDashboardGrid } from "./grid-plan";

describe("planDashboardGrid", () => {
  it.each([
    [4, 7, true, { pinCo2: true }],
    [4, 8, true, { pinCo2: true }],
    [6, 9, true, { pinCo2: false }],
    [5, 7, true, { pinCo2: false }],
    [3, 7, true, { pinCo2: true }],
    [2, 7, true, { pinCo2: false }],
    [1, 7, true, { pinCo2: false }],
    [4, 8, false, { pinCo2: false }],
    [4, 9, false, { pinCo2: false }],
  ])(
    "plans %i columns with %i small tiles (co2 %s)",
    (columns, smallCount, hasCo2, expected) => {
      expect(planDashboardGrid({ columns, smallCount, hasCo2 })).toEqual(expected);
    },
  );
});
