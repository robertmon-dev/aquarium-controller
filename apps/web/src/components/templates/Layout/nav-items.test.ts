import type { Translate } from "@aquarium/i18n";
import { describe, expect, it } from "vitest";
import { navItems } from "./nav-items";

const t = ((key: string) => key) as Translate;

describe("navItems", () => {
  it("links the api docs after the settings", () => {
    const items = navItems(t);

    expect(items.map((item) => item.to)).toEqual([
      "/",
      "/lighting",
      "/history",
      "/notifications",
      "/settings",
      "/docs",
    ]);
    expect(items.at(-1)?.label).toBe("nav.docs");
  });
});
