import { describe, expect, it } from "vitest";
import { planDashboardGrid } from "./grid-plan";

describe("planDashboardGrid", () => {
  it.each([
    [4, 7, true, { pinCo2: true, stretch: { index: 6, span: 2 } }],
    [4, 8, true, { pinCo2: true, stretch: null }],
    [6, 9, true, { pinCo2: false, stretch: { index: 8, span: 2 } }],
    [5, 7, true, { pinCo2: false, stretch: null }],
    [3, 7, true, { pinCo2: true, stretch: null }],
    [2, 7, true, { pinCo2: false, stretch: { index: 6, span: 2 } }],
    [1, 7, true, { pinCo2: false, stretch: null }],
    [4, 8, false, { pinCo2: false, stretch: null }],
    [4, 9, false, { pinCo2: false, stretch: { index: 8, span: 4 } }],
  ])(
    "plans %i columns with %i small tiles (co2 %s)",
    (columns, smallCount, hasCo2, expected) => {
      expect(planDashboardGrid({ columns, smallCount, hasCo2 })).toEqual(expected);
    },
  );
});
