import type { Translate } from "@aquarium/i18n";
import { describe, expect, it } from "vitest";
import { navItems } from "./nav-items";

const t = ((key: string) => key) as Translate;

describe("navItems", () => {
  it("puts notifications first and the api docs last", () => {
    const items = navItems(t);

    expect(items.map((item) => item.to)).toEqual([
      "/notifications",
      "/",
      "/lighting",
      "/history",
      "/settings",
      "/docs",
    ]);
    expect(items.at(-1)?.label).toBe("nav.docs");
  });

  it("adds the debug screen before the api docs only in Debug", () => {
    expect(navItems(t, false).some((item) => item.to === "/debug")).toBe(false);

    const items = navItems(t, true);

    expect(items.map((item) => item.to).slice(-2)).toEqual(["/debug", "/docs"]);
    expect(items.at(-2)?.label).toBe("nav.debug");
  });
});
